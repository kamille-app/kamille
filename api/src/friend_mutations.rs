//! Friendship changes are claimed and applied together in SQL. Only fresh
//! successes tell Bun which notifications to send or dismiss after commit.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, mutations::mobile_key, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/social/friends", post(write))
        .route("/api/social/friends", delete(write))
        .route("/api/social/friend-requests/accept", post(write))
        .route("/api/social/friend-requests/decline", post(write))
        .route("/api/social/friend-requests/cancel", post(write))
        .route("/api/v1/friend-requests/{userId}", put(write))
        .route("/api/v1/friend-requests/{userId}/accept", post(write))
        .route("/api/v1/friend-requests/{userId}/decline", post(write))
        .route("/api/v1/friend-requests/{userId}/cancel", post(write))
        .route("/api/v1/friends/{userId}", delete(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Web {
    data: Target,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Target {
    user_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mobile {
    data: Value,
    key: String,
    hash: String,
}

struct Command {
    action: &'static str,
    other_id: String,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn command(method: &Method, uri: &Uri, viewer: &str, body: &[u8]) -> Option<Command> {
    // Match the signed segments verbatim, including the case of the other ID.
    let parts = uri.path().split('/').collect::<Vec<_>>();
    let (action, target) = match (method.as_str(), parts.as_slice()) {
        ("POST", ["", "api", "social", "friends"]) => ("add", None),
        ("DELETE", ["", "api", "social", "friends"]) => ("remove", None),
        ("POST", ["", "api", "social", "friend-requests", "accept"]) => ("accept", None),
        ("POST", ["", "api", "social", "friend-requests", "decline"]) => ("decline", None),
        ("POST", ["", "api", "social", "friend-requests", "cancel"]) => ("cancel", None),
        ("PUT", ["", "api", "v1", "friend-requests", id]) => ("add", Some(*id)),
        ("DELETE", ["", "api", "v1", "friends", id]) => ("remove", Some(*id)),
        ("POST", ["", "api", "v1", "friend-requests", id, "accept"]) => ("accept", Some(*id)),
        ("POST", ["", "api", "v1", "friend-requests", id, "decline"]) => ("decline", Some(*id)),
        ("POST", ["", "api", "v1", "friend-requests", id, "cancel"]) => ("cancel", Some(*id)),
        _ => return None,
    };
    // No field needs escaping. Serde accepts positional structs, so check
    // object shape separately and decode the original bytes for duplicates.
    if !valid_id(viewer) || body.contains(&b'\\') || !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (other_id, key, hash) = if let Some(id) = target {
        let Mobile { data, key, hash } = serde_json::from_slice(body).ok()?;
        if !data.as_object()?.is_empty() {
            return None;
        }
        (id.to_owned(), Some(mobile_key(&key, &hash)?), Some(hash))
    } else {
        let raw: Value = serde_json::from_slice(body).ok()?;
        raw.get("data")?.as_object()?;
        let web: Web = serde_json::from_slice(body).ok()?;
        (web.data.user_id, None, None)
    };
    (valid_id(&other_id) && other_id != viewer).then_some(Command {
        action,
        other_id,
        key,
        hash,
    })
}

fn request_effect(effect: &Value) -> bool {
    effect.as_object().is_some_and(|o| o.len() == 2)
        && effect["email"].is_boolean()
        && effect["requestId"]
            .as_str()
            .is_some_and(|id| parse_uuid(id).is_some_and(|uuid| uuid.to_string() == id))
}

// Only web replies carry a relationship. A decline can leave a crossed
// outgoing request, and a cancellation can leave an incoming one.
fn valid_outcome(action: &str, effect: &Value, relationship: Option<&str>) -> bool {
    match (action, effect.as_str()) {
        ("add", Some("none")) => matches!(relationship, None | Some("friends" | "requested")),
        ("add" | "accept", Some("accept")) => matches!(relationship, None | Some("friends")),
        ("add", None) => matches!(relationship, None | Some("requested")) && request_effect(effect),
        ("decline", Some("decline")) => {
            matches!(relationship, None | Some("none" | "friends" | "requested"))
        }
        ("cancel", Some("cancel")) => {
            matches!(relationship, None | Some("none" | "friends" | "incoming"))
        }
        ("remove", Some("remove")) => matches!(relationship, None | Some("none")),
        _ => false,
    }
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let effect = &value["effect"];
    let valid = if cmd.key.is_some() {
        // Replays precede entity checks and must never repeat an effect.
        value == json!({"status":200,"result":null,"replayed":true})
            || (valid_outcome(cmd.action, effect, None)
                && value == json!({"status":200,"result":null,"replayed":false,"effect":effect}))
    } else {
        let relationship = value["relationship"].as_str()?;
        value.as_object()?.len() == 2 && valid_outcome(cmd.action, effect, Some(relationship))
    };
    valid.then(|| Json(value).into_response())
}

fn failure(state: Option<&str>, mobile: bool) -> Response {
    let (status, code) = match state {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private friendship mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code}))).into_response()
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &verified.user_id, &body) else {
        return failure(Some("22023"), false);
    };
    let mobile = cmd.key.is_some();
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, mobile);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_change_friendship($1,$2,$3,$4,$5,$6)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(&cmd.other_id)
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None, mobile);
            }
            return failure(code.as_deref(), mobile);
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None, mobile);
    };
    // Even a handoff retains the operation claim. An uncertain commit must
    // never release a handoff or trigger post-commit work in Bun.
    if tx.commit().await.is_err() {
        return failure(None, mobile);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
        middleware,
    };
    use tower::ServiceExt;

    const VIEWER: &str = "User_a-9";
    const OTHER: &str = "user_a-9";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";
    const REQUEST: &str = "d4f20b38-a1c8-403f-acf2-71c69afd019e";
    const ROUTES: [(&str, &str, &str, bool); 10] = [
        ("POST", "/api/social/friends", "add", false),
        (
            "POST",
            "/api/social/friend-requests/accept",
            "accept",
            false,
        ),
        (
            "POST",
            "/api/social/friend-requests/decline",
            "decline",
            false,
        ),
        (
            "POST",
            "/api/social/friend-requests/cancel",
            "cancel",
            false,
        ),
        ("DELETE", "/api/social/friends", "remove", false),
        ("PUT", "/api/v1/friend-requests/{userId}", "add", true),
        (
            "POST",
            "/api/v1/friend-requests/{userId}/accept",
            "accept",
            true,
        ),
        (
            "POST",
            "/api/v1/friend-requests/{userId}/decline",
            "decline",
            true,
        ),
        (
            "POST",
            "/api/v1/friend-requests/{userId}/cancel",
            "cancel",
            true,
        ),
        ("DELETE", "/api/v1/friends/{userId}", "remove", true),
    ];

    fn envelope(mobile: bool, other: &str) -> Value {
        if mobile {
            json!({"data":{},"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":{"userId":other}})
        }
    }

    fn parse(method: &str, route: &str, viewer: &str, other: &str, raw: &str) -> Option<Command> {
        let path = route.replace("{userId}", other);
        let uri = format!("{path}?userId=spoof&action=cancel").parse().ok()?;
        command(&method.parse().unwrap(), &uri, viewer, raw.as_bytes())
    }

    fn fixture(method: &str, route: &str, mobile: bool) -> Command {
        let raw = envelope(mobile, OTHER).to_string();
        parse(method, route, VIEWER, OTHER, &raw).unwrap()
    }

    #[test]
    fn signed_method_and_raw_path_select_the_action_client_and_mobile_target() {
        for (method, route, action, mobile) in ROUTES {
            let raw = envelope(mobile, OTHER).to_string();
            let cmd = parse(method, route, VIEWER, OTHER, &raw).unwrap();
            assert_eq!(cmd.action, action);
            assert_eq!(cmd.other_id, OTHER);
            assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
            assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
            for wrong in ["GET", "PATCH", "PUT", "DELETE", "POST"] {
                if !ROUTES.iter().any(|&(m, r, _, _)| m == wrong && r == route) {
                    assert!(parse(wrong, route, VIEWER, OTHER, &raw).is_none());
                }
            }
            assert!(parse(method, &format!("{route}/"), VIEWER, OTHER, &raw).is_none());
            let wrong_client = envelope(!mobile, OTHER).to_string();
            assert!(parse(method, route, VIEWER, OTHER, &wrong_client).is_none());
            assert!(parse(method, route, OTHER, OTHER, &raw).is_none());
            for id in [
                "",
                "a.b",
                "a:b",
                "a/b",
                "a b",
                "ä",
                "%75ser",
                "x%2Fy",
                &"a".repeat(129),
            ] {
                assert!(parse(method, route, id, OTHER, &raw).is_none(), "{id}");
                let bad = envelope(mobile, id).to_string();
                assert!(parse(method, route, VIEWER, id, &bad).is_none(), "{id}");
            }
            for id in ["_", "-", "9", "accept", &"A".repeat(128)] {
                let raw = envelope(mobile, id).to_string();
                let cmd = parse(method, route, VIEWER, id, &raw).unwrap();
                assert_eq!(cmd.other_id, id);
                assert_eq!(cmd.action, action);
            }
        }
    }

    #[test]
    fn requires_exact_objects_and_only_mobile_credentials() {
        for (method, route, _, mobile) in ROUTES {
            let reject = |raw: &str| {
                assert!(
                    parse(method, route, VIEWER, OTHER, raw).is_none(),
                    "{route} {raw}"
                )
            };
            let valid = envelope(mobile, OTHER);
            for raw in [
                "",
                "null",
                "[]",
                "{}",
                "{}{}",
                r#"[{"userId":"other"}]"#,
                r#"{"data":["other"]}"#,
                r#"{"data":{"userId":"a","userId":"b"}}"#,
                r#"{"data":{"userId":"\u0061"}}"#,
                &json!([{}, KEY, "a9".repeat(32)]).to_string(),
            ] {
                reject(raw);
            }
            for field in valid.as_object().unwrap().keys() {
                let mut body = valid.clone();
                body.as_object_mut().unwrap().remove(field);
                reject(&body.to_string());
                body[field] = Value::Null;
                reject(&body.to_string());
                reject(&format!(
                    r#"{{"{field}":{},{}"#,
                    valid[field],
                    &valid.to_string()[1..]
                ));
            }
            for field in [
                "action",
                "friend",
                "userId",
                "viewer",
                "operationId",
                "otherId",
                "client",
                "extra",
            ] {
                let mut body = valid.clone();
                body[field] = json!("accept");
                reject(&body.to_string());
                let mut body = valid.clone();
                body["data"][field] = Value::Null;
                reject(&body.to_string());
            }
            for data in [
                json!([]),
                json!([OTHER]),
                json!({"userId":false}),
                json!({"userId":null}),
                envelope(!mobile, OTHER)["data"].clone(),
            ] {
                let mut body = valid.clone();
                body["data"] = data;
                reject(&body.to_string());
            }
            if mobile {
                for (field, bad) in [
                    ("key", KEY.replace('-', "")),
                    ("key", KEY.replace("509C", "909C")),
                    ("key", KEY.replace("B385", "C385")),
                    ("hash", "a".repeat(63)),
                    ("hash", "a".repeat(65)),
                    ("hash", "A".repeat(64)),
                    ("hash", "g".repeat(64)),
                ] {
                    let mut body = valid.clone();
                    body[field] = json!(bad);
                    reject(&body.to_string());
                }
            } else {
                for field in ["key", "hash"] {
                    let mut body = valid.clone();
                    body[field] = envelope(true, OTHER)[field].clone();
                    reject(&body.to_string());
                }
            }
        }
    }

    async fn expect_json(reply: Response, status: u16, value: &Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        assert_eq!(
            to_bytes(reply.into_body(), 8192).await.unwrap(),
            value.to_string()
        );
    }

    fn fresh(mobile: bool, relationship: &str, effect: &Value) -> Value {
        if mobile {
            json!({"status":200,"result":null,"replayed":false,"effect":effect})
        } else {
            json!({"relationship":relationship,"effect":effect})
        }
    }

    #[tokio::test]
    async fn fresh_replies_bind_effects_and_possible_relationships_to_each_action() {
        for (method, route, action, mobile) in ROUTES {
            let cmd = fixture(method, route, mobile);
            for (effect, allowed) in [
                (json!("none"), &["add"][..]),
                (json!("accept"), &["add", "accept"][..]),
                (json!("decline"), &["decline"][..]),
                (json!("cancel"), &["cancel"][..]),
                (json!("remove"), &["remove"][..]),
                (json!({"requestId":REQUEST,"email":true}), &["add"][..]),
                (json!({"requestId":REQUEST,"email":false}), &["add"][..]),
            ] {
                let relationships: &[&str] = match action {
                    "add" if effect == "none" => &["friends", "requested"],
                    "add" if effect.is_object() => &["requested"],
                    "add" | "accept" => &["friends"],
                    "decline" => &["friends", "requested", "none"],
                    "cancel" => &["friends", "incoming", "none"],
                    "remove" => &["none"],
                    _ => unreachable!(),
                };
                let candidates: &[&str] = if mobile {
                    &[""]
                } else {
                    &["friends", "requested", "incoming", "none", "self"]
                };
                for &relationship in candidates {
                    let value = fresh(mobile, relationship, &effect);
                    let reply = checked_reply(&cmd, value.clone());
                    if allowed.contains(&action)
                        && (mobile || relationships.contains(&relationship))
                    {
                        expect_json(reply.unwrap(), 200, &value).await;
                        assert!(
                            checked_reply(&cmd, fresh(!mobile, relationship, &effect)).is_none()
                        );
                        for field in value.as_object().unwrap().keys() {
                            let mut missing = value.clone();
                            missing.as_object_mut().unwrap().remove(field);
                            assert!(checked_reply(&cmd, missing).is_none());
                        }
                        let mut extra = value.clone();
                        extra["extra"] = Value::Null;
                        assert!(checked_reply(&cmd, extra).is_none());
                    } else {
                        assert!(reply.is_none(), "{action} {value}");
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_malformed_request_effects_on_both_clients() {
        for (method, route, action, mobile) in ROUTES {
            if action != "add" {
                continue;
            }
            let cmd = fixture(method, route, mobile);
            for effect in [
                Value::Null,
                json!("request"),
                json!({}),
                json!([REQUEST, true]),
                json!({"requestId":REQUEST}),
                json!({"requestId":REQUEST,"email":null}),
                json!({"requestId":REQUEST,"email":1}),
                json!({"requestId":REQUEST,"email":"true"}),
                json!({"requestId":REQUEST,"email":false,"extra":null}),
                json!({"requestId":"bad","email":true}),
                json!({"requestId":REQUEST.to_uppercase(),"email":true}),
                json!({"requestId":REQUEST.replace('-',""),"email":true}),
            ] {
                assert!(
                    checked_reply(&cmd, fresh(mobile, "requested", &effect)).is_none(),
                    "{effect}"
                );
            }
        }
    }

    #[tokio::test]
    async fn only_exact_mobile_receipts_may_replay_and_they_never_carry_effects() {
        for (method, route, action, mobile) in ROUTES {
            let cmd = fixture(method, route, mobile);
            let replay = json!({"status":200,"result":null,"replayed":true});
            let reply = checked_reply(&cmd, replay.clone());
            if mobile {
                expect_json(reply.unwrap(), 200, &replay).await;
            } else {
                assert!(reply.is_none());
            }
            let effect = if action == "add" {
                json!("none")
            } else {
                json!(action)
            };
            for receipt in [replay, fresh(true, "", &effect)] {
                for (field, bad) in [
                    ("status", json!(204)),
                    ("status", json!("200")),
                    ("result", json!({"id":REQUEST})),
                    ("replayed", json!(1)),
                    ("relationship", json!("friends")),
                    ("code", json!("unexecuted")),
                    ("effect", Value::Null),
                ] {
                    let mut invalid = receipt.clone();
                    invalid[field] = bad;
                    assert!(checked_reply(&cmd, invalid.clone()).is_none(), "{invalid}");
                }
                let mut flipped = receipt.clone();
                flipped["replayed"] = json!(!receipt["replayed"].as_bool().unwrap());
                assert!(checked_reply(&cmd, flipped).is_none());
                for field in receipt.as_object().unwrap().keys() {
                    let mut missing = receipt.clone();
                    missing.as_object_mut().unwrap().remove(field);
                    assert!(checked_reply(&cmd, missing).is_none());
                }
            }
        }
    }

    #[tokio::test]
    async fn only_the_exact_handoff_allows_bun_to_continue() {
        for (method, route, _, mobile) in ROUTES {
            let cmd = fixture(method, route, mobile);
            for bad in [
                Value::Null,
                json!({}),
                json!({"code":"unexecuted","extra":null}),
                json!({"code":"not_found"}),
                json!({"unexecuted":true}),
            ] {
                assert!(checked_reply(&cmd, bad).is_none());
            }
            let reply = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
            assert_eq!(reply.status(), 204);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
        }
        for mobile in [false, true] {
            for (state, status, code) in [
                (Some("K0001"), 409, "replay"),
                (Some("K0004"), 404, "not_found"),
                (Some("22023"), 400, "bad_request"),
                (Some("K0003"), 500, "internal_error"),
                (Some("K0007"), 500, "internal_error"),
                (Some("57014"), 500, "internal_error"),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(state, mobile), status, &json!({"code":code})).await;
            }
        }
        expect_json(
            failure(Some("K0002"), true),
            409,
            &json!({"code":"idempotency_key_reused"}),
        )
        .await;
        expect_json(
            failure(Some("K0002"), false),
            500,
            &json!({"code":"internal_error"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_canonical_bounded_writes_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: VIEWER.into(),
                operation_id: parse_uuid(REQUEST).unwrap(),
            }))
            .layer(middleware::from_fn(crate::observe));
        for (method, route, _, mobile) in ROUTES {
            let room = 8192 - envelope(mobile, OTHER).to_string().len();
            for (verb, other, padding, status) in [
                ("PATCH", OTHER, 0, 405),
                (method, VIEWER, 0, 400),
                (method, "%75ser_a-9", 0, 400),
                (method, OTHER, room + 1, 413),
                (method, OTHER, room, 500),
                (method, OTHER, 0, 500),
            ] {
                let body = envelope(mobile, other);
                let request = Request::builder()
                    .method(verb)
                    .uri(route.replace("{userId}", other))
                    .header("x-kamille-write", "unexecuted")
                    .body(Body::from(format!("{body}{}", " ".repeat(padding))))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status(), status, "{verb} {route}");
                assert_eq!(reply.headers()["x-kamille-route"], route);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
