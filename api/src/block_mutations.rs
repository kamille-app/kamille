//! Private block writes and prepared reports of visible people. Bun owns
//! report preparation, notifications and the public response.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, post, put},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Variant, Version};

use crate::{
    database::PREPARE, mutations::mobile_key, nutrition::js_trim, write_auth::VerifiedWrite,
};

pub(crate) fn routes() -> Router<PgPool> {
    let blocks = Router::new()
        .route("/api/social/blocks", post(write))
        .route("/api/social/blocks", delete(write))
        .route("/api/v1/blocked-people/{userId}", put(write))
        .route("/api/v1/blocked-people/{userId}", delete(write))
        .layer(DefaultBodyLimit::max(8192));
    let reports = Router::new()
        .route("/api/social/reports", post(write))
        .route("/api/v1/reports", post(write))
        .layer(DefaultBodyLimit::max(32_768));
    blocks.merge(reports)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    data: T,
    key: Option<String>,
    hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Block {
    user_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Report {
    user_id: String,
    id: Option<Uuid>,
    reason: String,
    note: Option<String>,
    snapshot: Snapshot,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Snapshot {
    display_name: String,
    username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bio: Option<String>,
}

enum Action {
    Block { user_id: String, add: bool },
    Report(Report),
}

struct Command {
    action: Action,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn valid_user(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn valid_text(s: &str) -> bool {
    !s.contains('\0') && s.encode_utf16().count() <= 1000
}

fn envelope<T: DeserializeOwned>(
    body: &[u8],
    mobile: bool,
) -> Option<(T, Option<Uuid>, Option<String>)> {
    // Decode the original bytes to reject repeated fields, even escaped keys.
    let Envelope { data, key, hash } = serde_json::from_slice::<Envelope<T>>(body).ok()?;
    let key = match (mobile, key, hash.as_deref()) {
        (false, None, None) => None,
        (true, Some(key), Some(hash)) => Some(mobile_key(&key, hash)?),
        _ => return None,
    };
    Some((data, key, hash))
}

fn command(viewer: &str, method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Serde also accepts positional structs and treats explicit nulls as
    // omitted Options. Check object shape and nullable fields separately.
    let raw: Value = serde_json::from_slice(body).ok()?;
    if raw.as_object()?.values().any(Value::is_null) {
        return None;
    }
    let data = raw.get("data")?.as_object()?;
    let other = data.get("userId")?.as_str()?;
    if !valid_user(viewer) || !valid_user(other) || viewer == other {
        return None;
    }

    let path = uri.path();
    let mobile = path.starts_with("/api/v1/");
    if matches!(path, "/api/social/reports" | "/api/v1/reports") {
        if method != Method::POST || !data.contains_key("note") || data.contains_key("id") != mobile
        {
            return None;
        }
        let snapshot = data.get("snapshot")?.as_object()?;
        if !snapshot.contains_key("username") || snapshot.get("bio").is_some_and(Value::is_null) {
            return None;
        }
        let (report, key, hash) = envelope::<Report>(body, mobile)?;
        if mobile {
            let id = report.id?;
            if id.get_variant() != Variant::RFC4122
                || id.get_version() != Some(Version::Random)
                || data.get("id")?.as_str()? != id.to_string()
            {
                return None;
            }
        }
        let profile = &report.snapshot;
        if !matches!(
            report.reason.as_str(),
            "spam" | "harassment" | "sexual" | "violence" | "impersonation" | "other"
        ) || report
            .note
            .as_deref()
            .is_some_and(|s| s.is_empty() || js_trim(s) != s || !valid_text(s))
            || !valid_text(&profile.display_name)
            || !profile.username.as_deref().is_none_or(valid_text)
            || !profile.bio.as_deref().is_none_or(valid_text)
        {
            return None;
        }
        return Some(Command {
            action: Action::Report(report),
            key,
            hash,
        });
    }

    let (block, key, hash) = envelope::<Block>(body, mobile)?;
    let user_id = if mobile {
        // Compare the signed segment before percent decoding. A query or a
        // different spelling of the same path cannot select another person.
        let target = path.strip_prefix("/api/v1/blocked-people/")?;
        if target != block.user_id {
            return None;
        }
        target.to_owned()
    } else {
        if path != "/api/social/blocks" {
            return None;
        }
        block.user_id
    };
    let add = match (mobile, method) {
        (false, &Method::POST) | (true, &Method::PUT) => true,
        (_, &Method::DELETE) => false,
        _ => return None,
    };
    Some(Command {
        action: Action::Block { user_id, add },
        key,
        hash,
    })
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    let expected = match &cmd.action {
        Action::Block { .. } => {
            let changed = value["changed"].as_bool()?;
            if cmd.key.is_some() {
                let replayed = value["replayed"].as_bool()?;
                if replayed && changed {
                    return None;
                }
                json!({"status":200,"result":null,"replayed":replayed,"changed":changed})
            } else {
                json!({"changed":changed})
            }
        }
        Action::Report(report) => {
            if value == json!({"code":"unexecuted"}) {
                return Some(
                    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
                );
            }
            if cmd.key.is_some() {
                let replayed = value["replayed"].as_bool()?;
                let id = report.id?;
                json!({"status":201,"result":{"id":id,"alreadyReported":false,"userId":report.user_id},"replayed":replayed})
            } else {
                json!({"alreadyReported":false})
            }
        }
    };
    (value == expected).then(|| Json(value).into_response())
}

fn failure(state: Option<&str>, cmd: Option<&Command>) -> Response {
    let (status, code) = match state {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if cmd.is_some_and(|c| c.key.is_some()) => {
            (StatusCode::CONFLICT, "idempotency_key_reused")
        }
        Some("K0004")
            if cmd.is_some_and(|c| matches!(c.action, Action::Block { add: true, .. })) =>
        {
            (StatusCode::NOT_FOUND, "not_found")
        }
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private block or report write failed"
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
    let Some(cmd) = command(&verified.user_id, &method, &uri, &body) else {
        return failure(Some("22023"), None);
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, Some(&cmd));
    };
    let query = match &cmd.action {
        Action::Block { user_id, add } => sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_write_block($1,$2,$3,$4,$5,$6)",
        )
        .bind(&verified.user_id)
        .bind(verified.operation_id)
        .bind(user_id)
        .bind(*add),
        Action::Report(report) => sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_write_person_report($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(&verified.user_id)
        .bind(verified.operation_id)
        .bind(&report.user_id)
        .bind(report.id)
        .bind(&report.reason)
        .bind(report.note.as_deref())
        .bind(sqlx::types::Json(&report.snapshot)),
    };
    let result = query
        .bind(cmd.key)
        .bind(cmd.hash.as_deref())
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await;

    // A report handoff also needs a committed operation claim. Neither an
    // unexpected receipt nor an uncertain commit authorizes a local retry.
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None, Some(&cmd));
            }
            return failure(code.as_deref(), Some(&cmd));
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None, Some(&cmd));
    };
    if tx.commit().await.is_err() {
        return failure(None, Some(&cmd));
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_uuid;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
        middleware,
    };
    use tower::ServiceExt;

    const VIEWER: &str = "viewer_1";
    const OTHER: &str = "Other-2";
    const ID: &str = "7b99e94a-e9fd-4412-a882-9719e66841ce";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";
    const WEB_BLOCK: &str = "/api/social/blocks";
    const APP_BLOCK: &str = "/api/v1/blocked-people/{userId}";
    const WEB_REPORT: &str = "/api/social/reports";
    const APP_REPORT: &str = "/api/v1/reports";
    const ROUTES: [(Method, &str); 6] = [
        (Method::POST, WEB_BLOCK),
        (Method::DELETE, WEB_BLOCK),
        (Method::PUT, APP_BLOCK),
        (Method::DELETE, APP_BLOCK),
        (Method::POST, WEB_REPORT),
        (Method::POST, APP_REPORT),
    ];

    fn mobile(route: &str) -> bool {
        matches!(route, APP_BLOCK | APP_REPORT)
    }

    fn is_report(route: &str) -> bool {
        matches!(route, WEB_REPORT | APP_REPORT)
    }

    fn uri(route: &str, target: &str) -> Uri {
        let path = route.replace("{userId}", target);
        format!("{path}?userId=elsewhere&add=false&id={KEY}")
            .parse()
            .unwrap()
    }

    fn body(route: &str) -> Value {
        let mut data = json!({"userId":OTHER});
        if is_report(route) {
            data["reason"] = json!("spam");
            data["note"] = Value::Null;
            data["snapshot"] = json!({"displayName":"Fixture","username":null});
            if mobile(route) {
                data["id"] = json!(ID);
            }
        }
        if mobile(route) {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(method: &Method, route: &str, input: &Value) -> Option<Command> {
        command(
            VIEWER,
            method,
            &uri(route, OTHER),
            input.to_string().as_bytes(),
        )
    }

    #[test]
    fn binds_signed_method_client_and_target_for_all_six_actions() {
        for (method, route) in ROUTES {
            let input = body(route);
            let cmd = parse(&method, route, &input).unwrap();
            assert_eq!(cmd.key, mobile(route).then(|| parse_uuid(KEY).unwrap()));
            assert_eq!(cmd.hash, mobile(route).then(|| "a9".repeat(32)));
            match cmd.action {
                Action::Block { user_id, add } => {
                    assert!(!is_report(route));
                    assert_eq!(user_id, OTHER);
                    assert_eq!(add, method != Method::DELETE);
                }
                Action::Report(report) => {
                    assert!(is_report(route));
                    assert_eq!(report.user_id, OTHER);
                    assert_eq!(report.id, mobile(route).then(|| parse_uuid(ID).unwrap()));
                    assert_eq!(report.note, None);
                    assert_eq!(
                        serde_json::to_value(report.snapshot).unwrap(),
                        input["data"]["snapshot"]
                    );
                }
            }
            let raw = input.to_string();
            let parse_path =
                |target: &str| command(VIEWER, &method, &uri(route, target), raw.as_bytes());
            if route == APP_BLOCK {
                for target in [
                    "other-2",
                    "%4Fther-2",
                    "Other%2D2",
                    "elsewhere",
                    "Other-2/more",
                    "",
                ] {
                    assert!(parse_path(target).is_none(), "{target}");
                }
            }
            for viewer in ["", OTHER, "a.b", "a:b", "a b", "é", &"v".repeat(129)] {
                assert!(command(viewer, &method, &uri(route, OTHER), raw.as_bytes()).is_none());
            }
            for target in [
                "",
                VIEWER,
                "a.b",
                "a:b",
                "a b",
                "é",
                "a\0b",
                "a\n",
                &"a".repeat(129),
            ] {
                let mut wrong = input.clone();
                wrong["data"]["userId"] = json!(target);
                assert!(parse(&method, route, &wrong).is_none());
            }
            let target = "Z_9-".repeat(32);
            let mut boundary = input;
            boundary["data"]["userId"] = json!(target);
            assert!(
                command(
                    &"v".repeat(128),
                    &method,
                    &uri(route, &target),
                    boundary.to_string().as_bytes()
                )
                .is_some()
            );
        }
    }

    #[test]
    fn rejects_mixed_envelopes_positional_arrays_and_duplicate_or_extra_fields() {
        for (method, route) in ROUTES {
            let input = body(route);
            let raw = input.to_string();
            let reject = |s: String| {
                assert!(command(VIEWER, &method, &uri(route, OTHER), s.as_bytes()).is_none())
            };
            reject(json!([input["data"], input["key"], input["hash"]]).to_string());
            reject(raw.replacen('{', r#"{"data":{},"#, 1));
            reject(raw.replacen('{', r#"{"viewerId":"x","#, 1));
            reject(raw.replace(r#""userId":"#, r#""\u0075serId":"other","userId":"#));
            for data in [
                Value::Null,
                json!([OTHER]),
                json!({}),
                body(if is_report(route) {
                    WEB_BLOCK
                } else {
                    WEB_REPORT
                })["data"]
                    .clone(),
            ] {
                let mut wrong = input.clone();
                wrong["data"] = data;
                reject(wrong.to_string());
            }
            for field in [
                "add",
                "target",
                "postId",
                "commentId",
                "alsoBlock",
                "metadata",
                "operationId",
                "keepIfHidden",
            ] {
                let mut wrong = input.clone();
                wrong["data"][field] = json!(false);
                reject(wrong.to_string());
            }
            for field in ["key", "hash"] {
                let mut wrong = input.clone();
                wrong[field] = Value::Null;
                reject(wrong.to_string());
                if mobile(route) {
                    wrong.as_object_mut().unwrap().remove(field);
                    reject(wrong.to_string());
                    reject(format!(r#"{{"{field}":{},{}"#, input[field], &raw[1..]));
                }
            }
            let mut mixed = body(if mobile(route) { WEB_BLOCK } else { APP_BLOCK });
            mixed["data"] = input["data"].clone();
            reject(mixed.to_string());
            if mobile(route) {
                for (field, invalid) in [
                    ("key", KEY.replace('-', "")),
                    ("key", KEY.replace("B385", "C385")),
                    ("hash", "1".repeat(63)),
                    ("hash", "1".repeat(65)),
                    ("hash", "A".repeat(64)),
                    ("hash", "z".repeat(64)),
                ] {
                    let mut wrong = input.clone();
                    wrong[field] = json!(invalid);
                    reject(wrong.to_string());
                }
            }
        }
    }

    #[test]
    fn requires_a_prepared_person_snapshot_and_only_a_canonical_mobile_v4_id() {
        for route in [WEB_REPORT, APP_REPORT] {
            let valid = body(route);
            let accepts = |input: &Value| parse(&Method::POST, route, input).is_some();
            for field in valid["data"].as_object().unwrap().keys() {
                let mut wrong = valid.clone();
                wrong["data"].as_object_mut().unwrap().remove(field);
                assert!(!accepts(&wrong), "{field}");
            }
            for id in [
                Value::Null,
                json!(ID.to_uppercase()),
                json!(ID.replace('-', "")),
                json!(ID.replace("4412", "5412")),
                json!(ID.replace("a882", "c882")),
                json!(KEY.to_lowercase()),
                json!(ID),
            ] {
                let mut input = valid.clone();
                input["data"]["id"] = id.clone();
                assert_eq!(accepts(&input), mobile(route) && id == ID);
            }
            for snapshot in [
                Value::Null,
                json!(["Fixture", null]),
                json!({"displayName":"Fixture"}),
                json!({"username":null}),
                json!({"displayName":null,"username":null}),
                json!({"displayName":"Fixture","username":false}),
                json!({"displayName":"Fixture","username":null,"bio":null}),
                json!({"displayName":"Fixture","username":null,"id":OTHER}),
            ] {
                let mut wrong = valid.clone();
                wrong["data"]["snapshot"] = snapshot;
                assert!(!accepts(&wrong));
            }
            let raw = valid.to_string();
            for invalid in [
                raw.replace(
                    r#""username":null"#,
                    r#""username":"a","\u0075sername":null"#,
                ),
                raw.replace(r#""note":null"#, r#""note":null,"note":null"#),
                raw.replace("Fixture", r#"\ud800"#),
                raw.replace("Fixture", r#"\udc00"#),
                raw.replace(r#""note":null"#, r#""note":"\ud800""#),
            ] {
                assert!(
                    command(
                        VIEWER,
                        &Method::POST,
                        &uri(route, OTHER),
                        invalid.as_bytes()
                    )
                    .is_none()
                );
            }
        }
    }

    #[test]
    fn enforces_reason_trim_and_utf16_limits_without_rewriting_snapshot_fields() {
        for route in [WEB_REPORT, APP_REPORT] {
            let text = "🌱".repeat(500);
            let mut input = body(route);
            input["data"]["note"] = json!(text);
            input["data"]["snapshot"] = json!({"displayName":text,"username":text,"bio":text});
            for reason in [
                "spam",
                "harassment",
                "sexual",
                "violence",
                "impersonation",
                "other",
            ] {
                input["data"]["reason"] = json!(reason);
                let cmd = parse(&Method::POST, route, &input).unwrap();
                let Action::Report(report) = cmd.action else {
                    panic!()
                };
                assert_eq!(report.reason, reason);
                assert_eq!(report.note.as_deref(), Some(text.as_str()));
                assert_eq!(
                    serde_json::to_value(report.snapshot).unwrap(),
                    input["data"]["snapshot"]
                );
            }
            for field in [
                "/data/note",
                "/data/snapshot/username",
                "/data/snapshot/displayName",
                "/data/snapshot/bio",
            ] {
                for invalid in [json!(format!("{text}!")), json!("a\0b"), json!(42)] {
                    let mut wrong = input.clone();
                    *wrong.pointer_mut(field).unwrap() = invalid;
                    assert!(parse(&Method::POST, route, &wrong).is_none(), "{field}");
                }
            }
            for (field, invalid) in [
                ("reason", ""),
                ("reason", "Spam"),
                ("reason", "abuse"),
                ("reason", "other "),
                ("note", ""),
                ("note", " "),
                ("note", " leading"),
                ("note", "trailing\u{a0}"),
                ("note", "\u{feff}bom"),
            ] {
                let mut wrong = input.clone();
                wrong["data"][field] = json!(invalid);
                assert!(parse(&Method::POST, route, &wrong).is_none());
            }
            input["data"]["snapshot"] = json!({"displayName":" A ","username":"","bio":" "});
            input["data"]["note"] = json!("a\nb");
            let cmd = parse(&Method::POST, route, &input).unwrap();
            let Action::Report(report) = cmd.action else {
                panic!()
            };
            assert_eq!(
                serde_json::to_value(report.snapshot).unwrap(),
                input["data"]["snapshot"]
            );
        }
    }

    async fn expect_json(reply: Response, status: u16, value: Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        assert_eq!(
            to_bytes(reply.into_body(), 8192).await.unwrap(),
            value.to_string()
        );
    }

    #[tokio::test]
    async fn accepts_only_exact_web_results_and_action_specific_mobile_receipts() {
        for (method, route) in ROUTES {
            let cmd = parse(&method, route, &body(route)).unwrap();
            let result = json!({"id":ID,"alreadyReported":false,"userId":OTHER});
            let web_report = json!({"alreadyReported":false});
            let mut replies = vec![];
            for changed in [false, true] {
                replies.push((WEB_BLOCK, json!({"changed":changed})));
                for replayed in [false, true] {
                    let receipt =
                        json!({"status":200,"result":null,"replayed":replayed,"changed":changed});
                    if changed && replayed {
                        assert!(checked_reply(&cmd, receipt).is_none());
                    } else {
                        replies.push((APP_BLOCK, receipt));
                    }
                }
            }
            replies.push((WEB_REPORT, web_report));
            for replayed in [false, true] {
                replies.push((
                    APP_REPORT,
                    json!({"status":201,"result":result,"replayed":replayed}),
                ));
            }
            for (expected_route, valid) in replies {
                if route != expected_route {
                    assert!(checked_reply(&cmd, valid).is_none());
                    continue;
                }
                expect_json(
                    checked_reply(&cmd, valid.clone()).unwrap(),
                    200,
                    valid.clone(),
                )
                .await;
                for field in valid.as_object().unwrap().keys() {
                    let mut missing = valid.clone();
                    missing.as_object_mut().unwrap().remove(field);
                    assert!(checked_reply(&cmd, missing).is_none(), "{field}");
                }
                for (field, bad) in [
                    ("status", json!("200")),
                    ("status", json!(204)),
                    ("result", json!({})),
                    ("replayed", json!(0)),
                    ("changed", json!(1)),
                    ("alreadyReported", json!(true)),
                    ("extra", Value::Null),
                    ("code", json!("unexecuted")),
                ] {
                    let mut wrong = valid.clone();
                    wrong[field] = bad;
                    assert!(checked_reply(&cmd, wrong).is_none(), "{field}");
                }
                if route == APP_REPORT {
                    for (field, bad) in [
                        ("id", json!(KEY.to_lowercase())),
                        ("id", json!(ID.to_uppercase())),
                        ("userId", json!(VIEWER)),
                        ("alreadyReported", json!(true)),
                        ("snapshot", Value::Null),
                    ] {
                        let mut wrong = valid.clone();
                        wrong["result"][field] = bad;
                        assert!(checked_reply(&cmd, wrong).is_none(), "{field}");
                    }
                    let mut wrong = valid;
                    wrong["status"] = json!(200);
                    assert!(checked_reply(&cmd, wrong).is_none());
                }
            }
        }
    }

    #[tokio::test]
    async fn only_an_exact_retained_report_claim_authorizes_handoff() {
        for (method, route) in ROUTES {
            let cmd = parse(&method, route, &body(route)).unwrap();
            let reply = checked_reply(&cmd, json!({"code":"unexecuted"}));
            if is_report(route) {
                let reply = reply.unwrap();
                assert_eq!(reply.status(), 204);
                assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
                assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
            } else {
                assert!(reply.is_none());
            }
            for bad in [
                Value::Null,
                json!({}),
                json!("unexecuted"),
                json!({"code":"unexecuted","extra":null}),
                json!({"code":"K0007"}),
                json!({"code":"not_found"}),
                json!({"unexecuted":true}),
            ] {
                assert!(checked_reply(&cmd, bad).is_none());
            }
            let add = !is_report(route) && method != Method::DELETE;
            for (state, status, code) in [
                (Some("22023"), 400, "bad_request"),
                (Some("K0001"), 409, "replay"),
                (
                    Some("K0002"),
                    if mobile(route) { 409 } else { 500 },
                    if mobile(route) {
                        "idempotency_key_reused"
                    } else {
                        "internal_error"
                    },
                ),
                (
                    Some("K0004"),
                    if add { 404 } else { 500 },
                    if add { "not_found" } else { "internal_error" },
                ),
                (Some("K0003"), 500, "internal_error"),
                (Some("K0007"), 500, "internal_error"),
                (Some("57014"), 500, "internal_error"),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(state, Some(&cmd)), status, json!({"code":code})).await;
            }
        }
    }

    #[tokio::test]
    async fn route_templates_limits_and_closed_pool_failures_are_unambiguous() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: VIEWER.into(),
                operation_id: parse_uuid("d4f20b38-a1c8-403f-acf2-71c69afd019e").unwrap(),
            }))
            .layer(middleware::from_fn(crate::observe));
        for (method, route) in ROUTES {
            let raw = body(route).to_string();
            let limit = if is_report(route) { 32_768 } else { 8192 };
            let room = limit - raw.len();
            let wrong = match route {
                APP_BLOCK => Method::POST,
                WEB_BLOCK => Method::PUT,
                _ => Method::DELETE,
            };
            for (verb, payload, status) in [
                (wrong, raw.clone(), 405),
                (method.clone(), raw.replace(OTHER, VIEWER), 400),
                (
                    method.clone(),
                    format!("{raw}{}", " ".repeat(room + 1)),
                    413,
                ),
                (method.clone(), format!("{raw}{}", " ".repeat(room)), 500),
                (method, raw, 500),
            ] {
                let request = Request::builder()
                    .method(verb)
                    .uri(uri(route, OTHER))
                    .body(Body::from(payload))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status(), status);
                assert_eq!(reply.headers()["x-kamille-route"], route);
                assert!(!reply.headers().contains_key("x-kamille-write"));
                if status == 500 {
                    expect_json(reply, 500, json!({"code":"internal_error"})).await;
                } else if status == 400 {
                    expect_json(reply, 400, json!({"code":"bad_request"})).await;
                }
            }
        }
    }
}
