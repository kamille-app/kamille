//! Web addresses the shelf entry, mobile its catalogue title. Bun normalizes
//! mobile fields before signing and handles presentation after commit.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, mutations::mobile_key, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/watching/entries", post(add))
        .route("/api/watching/entries/{id}", patch(write))
        .route("/api/v1/watching/titles/{id}", patch(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Fields,
    key: Option<String>,
    hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Fields {
    status: Option<String>,
    rating: Option<i32>,
    liked: Option<bool>,
    visibility: Option<String>,
    expected_version: Option<i32>,
}

impl Fields {
    fn valid(&self, mobile: bool, has_rating: bool) -> bool {
        let status_ok = match self.status.as_deref() {
            None => true,
            Some("watchlist" | "watched" | "watching" | "finished" | "paused" | "dropped") => {
                !mobile
            }
            _ => false,
        };
        let has_change = has_rating
            || self.status.is_some()
            || self.liked.is_some()
            || self.visibility.is_some();
        has_change
            && status_ok
            && matches!(self.rating, None | Some(1..=10))
            && matches!(
                self.visibility.as_deref(),
                None | Some("private" | "followers" | "public")
            )
            && matches!(self.expected_version, None | Some(1..))
    }
}

struct Command {
    id: Uuid,
    data: Value,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Inspect the raw signed path, before any percent decoding.
    let (target, mobile) = match uri.path().strip_prefix("/api/v1/watching/titles/") {
        Some(target) => (target, true),
        None => (uri.path().strip_prefix("/api/watching/entries/")?, false),
    };
    let id = parse_uuid(target)?;
    // Decode the original bytes for duplicate keys and strict scalar types.
    // Keep the sparse object for SQL: rating:null clears, omission preserves.
    let Envelope {
        data: fields,
        key,
        hash,
    } = serde_json::from_slice(body).ok()?;
    let mut raw: Value = serde_json::from_slice(body).ok()?;
    let patch = raw.get("data")?.as_object()?;
    if raw.as_object()?.values().any(Value::is_null)
        || patch
            .iter()
            .any(|(name, value)| name != "rating" && value.is_null())
        || !fields.valid(mobile, patch.contains_key("rating"))
    {
        return None;
    }
    let key = match (mobile, key, hash.as_deref()) {
        (false, None, None) => None,
        (true, Some(key), Some(hash)) => Some(mobile_key(&key, hash)?),
        _ => return None,
    };
    Some(Command {
        id,
        data: raw["data"].take(),
        key,
        hash,
    })
}

fn unexecuted() -> Response {
    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
}

fn failure(code: Option<&str>, mobile: bool) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "invalid"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private watch entry patch failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if (cmd.key.is_some() && value == json!({"code":"not_added"}))
        || (cmd.data.get("expectedVersion").is_some()
            && value == json!({"code":"version_conflict"}))
        || (matches!(
            cmd.data["visibility"].as_str(),
            Some("public" | "followers")
        ) && value == json!({"code":"hidden_by_admin"}))
    {
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }
    if value == json!({"code":"unexecuted"}) {
        return Some(unexecuted());
    }
    // A fresh patch increments the version. Mobile replay precedes that check.
    let expected = if cmd.key.is_some() {
        let replayed = value["replayed"].as_bool()?;
        json!({"status":200,"result":null,"replayed":replayed})
    } else {
        json!({"id":cmd.id})
    };
    if value != expected
        || (cmd.data["expectedVersion"] == i32::MAX && value["replayed"].as_bool() != Some(true))
    {
        return None;
    }
    Some(Json(value).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Add {
    title_id: String,
    status: String,
}

fn addition(body: &[u8]) -> Option<(Uuid, String)> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Add { title_id, status } = serde_json::from_slice(body).ok()?;
    match status.as_str() {
        "watchlist" | "watched" | "watching" | "finished" | "paused" | "dropped" => {
            Some((parse_uuid(&title_id)?, status))
        }
        _ => None,
    }
}

async fn add(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some((title_id, status)) = addition(&body) else {
        return failure(Some("22023"), false);
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, false);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_add_watch_entry($1,$2,$3,$4)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(title_id)
            .bind(status)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let response = match result {
        Ok(value) if value == json!({"code":"title_gone"}) => {
            (StatusCode::CONFLICT, Json(value)).into_response()
        }
        Ok(value)
            if value.as_object().is_some_and(|map| map.len() == 1)
                && value["id"].as_str().and_then(parse_uuid).is_some() =>
        {
            Json(value).into_response()
        }
        Ok(_) => return failure(None, false),
        Err(error) => {
            return failure(
                error.as_database_error().and_then(|e| e.code()).as_deref(),
                false,
            );
        }
    };
    if tx.commit().await.is_err() {
        return failure(None, false);
    }
    response
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&uri, &body) else {
        return failure(Some("22023"), false);
    };
    let mobile = cmd.key.is_some();
    // Writer readiness requires READ COMMITTED.
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, mobile);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_patch_watch_entry($1,$2,$3,$4,$5,$6)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.id)
    .bind(&cmd.data)
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    // Both clients retain the claim on handoff. Only a confirmed commit permits it.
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
    };
    use tower::ServiceExt;

    #[test]
    fn shelf_add_accepts_only_resolved_titles_and_known_statuses() {
        let id = Uuid::from_u128(0x122b4321_1150_4888_8000_ffeeddccbbaa);
        assert!(
            addition(
                serde_json::to_string(&json!([id, "watchlist"]))
                    .unwrap()
                    .as_bytes()
            )
            .is_none()
        );
        assert_eq!(
            addition(&serde_json::to_vec(&json!({"titleId":id, "status":"watchlist"})).unwrap()),
            Some((id, "watchlist".into()))
        );
        for bad in [
            json!({"titleId":id,"status":"watchlist","userId":"other"}),
            json!({"titleId":id,"status":"done"}),
            json!({"titleId":"bad","status":"paused"}),
        ] {
            assert!(addition(&serde_json::to_vec(&bad).unwrap()).is_none());
        }
    }

    const ENTRY: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const TITLE: &str = "C57D9B77-7DF3-402E-8B90-D1FA5DD28EDF";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn path(mobile: bool) -> Uri {
        if mobile {
            format!("/api/v1/watching/titles/{TITLE}?version=99")
        } else {
            format!("/api/watching/entries/{ENTRY}?version=99")
        }
        .parse()
        .unwrap()
    }

    fn envelope(mobile: bool, data: Value) -> Value {
        if mobile {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(mobile: bool, data: Value) -> Option<Command> {
        command(&path(mobile), envelope(mobile, data).to_string().as_bytes())
    }

    #[test]
    fn preserves_sparse_normalized_changes_and_signed_versions() {
        for mobile in [false, true] {
            for data in [
                json!({"rating":null}),
                json!({"liked":false}),
                json!({"rating":1,"expectedVersion":1}),
                json!({"visibility":"private"}),
                json!({"visibility":"public","rating":null,"liked":false}),
                json!({"rating":10,"liked":true,"visibility":"followers","expectedVersion":i32::MAX}),
            ] {
                let cmd = parse(mobile, data.clone()).unwrap();
                assert_eq!(cmd.data, data);
                assert_eq!(
                    cmd.id,
                    parse_uuid(if mobile { TITLE } else { ENTRY }).unwrap()
                );
                assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
                assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
            }
        }
        for status in [
            "watchlist",
            "watched",
            "watching",
            "finished",
            "paused",
            "dropped",
        ] {
            let data = json!({"status":status});
            assert_eq!(parse(false, data.clone()).unwrap().data, data);
            assert!(parse(true, json!({"status":status,"rating":7})).is_none());
        }
    }

    #[test]
    fn requires_an_object_with_a_change_and_only_rating_can_be_null() {
        for mobile in [false, true] {
            for bad in [
                Value::Null,
                json!({}),
                json!({"expectedVersion":1}),
                json!(1),
                json!([null, 5, true, "private", 1]),
                json!({"liked":1}),
                json!({"liked":"true"}),
                json!({"liked":null,"rating":1}),
                json!({"status":"seen"}),
                json!({"status":null,"liked":true}),
                json!({"visibility":"friends"}),
                json!({"visibility":null,"liked":true}),
                json!({"rating":11}),
                json!({"rating":0.5}),
                json!({"liked":true,"expectedVersion":null}),
            ] {
                assert!(parse(mobile, bad.clone()).is_none(), "{bad}");
            }
            for bad in [
                json!(0),
                json!(-1),
                json!(1.0),
                json!(1.5),
                json!(2147483648_i64),
                json!("1"),
                json!(true),
                json!([]),
                json!({}),
            ] {
                for field in ["rating", "expectedVersion"] {
                    assert!(parse(mobile, json!({"liked":true,(field):bad})).is_none());
                }
            }
            for field in [
                "favouritePosition",
                "isFavorite",
                "version",
                "expected_version",
                "entryId",
                "titleId",
                "userId",
            ] {
                for v in [Value::Null, json!(1)] {
                    assert!(parse(mobile, json!({"liked":false,(field):v})).is_none());
                }
                let mut body = envelope(mobile, json!({"liked":true}));
                body[field] = json!(ENTRY);
                assert!(command(&path(mobile), body.to_string().as_bytes()).is_none());
            }
        }
    }

    #[test]
    fn rejects_wrong_envelopes_duplicate_fields_and_invalid_credentials() {
        for mobile in [false, true] {
            let valid = envelope(mobile, json!({"rating":null}));
            let reject =
                |body: String| assert!(command(&path(mobile), body.as_bytes()).is_none(), "{body}");
            reject(String::new());
            reject(envelope(!mobile, json!({"rating":null})).to_string());
            reject(
                valid
                    .to_string()
                    .replace(r#""rating":null"#, r#""rating":null,"rat\u0069ng":2"#),
            );
            for field in valid.as_object().unwrap().keys() {
                let mut missing = valid.clone();
                missing.as_object_mut().unwrap().remove(field);
                reject(missing.to_string());
                reject(format!(
                    r#"{{"{field}":{},{}"#,
                    valid[field],
                    &valid.to_string()[1..]
                ));
                let mut null = valid.clone();
                null[field] = Value::Null;
                reject(null.to_string());
            }
        }
        for raw in [
            r#"[{"rating":null}]"#,
            r#"{"data":{"rating":null},"key":null}"#,
            r#"{"data":{"rating":null},"hash":null}"#,
        ] {
            assert!(command(&path(false), raw.as_bytes()).is_none());
        }
        let valid = envelope(true, json!({"rating":null}));
        let reject = |body: String| assert!(command(&path(true), body.as_bytes()).is_none());
        reject(json!([{"rating":null}, KEY, valid["hash"]]).to_string());
        for (field, bad) in [
            ("key", KEY.replace('-', "")),
            ("key", ENTRY.replace("5412", "9412")),
            ("hash", "A".repeat(64)),
            ("hash", "f".repeat(63)),
            ("hash", "f".repeat(65)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = valid.clone();
            body[field] = json!(bad);
            reject(body.to_string());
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
    async fn web_requires_the_canonical_entry_id_and_mobile_an_exact_200_receipt() {
        let web = parse(false, json!({"liked":true})).unwrap();
        let mobile = parse(true, json!({"rating":null,"expectedVersion":1})).unwrap();
        let conflict = json!({"code":"version_conflict"});
        assert!(checked_reply(&web, conflict.clone()).is_none());
        expect_json(
            checked_reply(&mobile, conflict.clone()).unwrap(),
            409,
            conflict,
        )
        .await;
        let patched = json!({"id":ENTRY.to_lowercase()});
        expect_json(
            checked_reply(&web, patched.clone()).unwrap(),
            200,
            patched.clone(),
        )
        .await;
        assert!(checked_reply(&mobile, patched).is_none());
        for bad in [
            json!({"id":ENTRY}),
            json!({"id":TITLE.to_lowercase()}),
            json!({"id":null}),
            json!({"id":ENTRY.to_lowercase(),"extra":null}),
            json!({"patched":true}),
        ] {
            assert!(checked_reply(&web, bad).is_none());
        }
        for replayed in [false, true] {
            let receipt = json!({"status":200,"result":null,"replayed":replayed});
            expect_json(
                checked_reply(&mobile, receipt.clone()).unwrap(),
                200,
                receipt.clone(),
            )
            .await;
            assert!(checked_reply(&web, receipt.clone()).is_none());
            for field in ["result", "replayed", "status"] {
                let mut missing = receipt.clone();
                missing.as_object_mut().unwrap().remove(field);
                assert!(checked_reply(&mobile, missing).is_none());
            }
            for (field, bad) in [
                ("status", json!(204)),
                ("status", json!("200")),
                ("status", json!(200.0)),
                ("result", json!({"id":TITLE.to_lowercase()})),
                ("replayed", json!(0)),
                ("extra", Value::Null),
            ] {
                let mut wrong = receipt.clone();
                wrong[field] = bad;
                assert!(checked_reply(&mobile, wrong).is_none());
            }
        }
    }

    #[test]
    fn exhausted_versions_preclude_fresh_success() {
        let data = json!({"rating":null,"expectedVersion":i32::MAX});
        let web = parse(false, data.clone()).unwrap();
        let mobile = parse(true, data).unwrap();
        for cmd in [&web, &mobile] {
            assert_eq!(
                checked_reply(cmd, json!({"code":"unexecuted"}))
                    .unwrap()
                    .status(),
                204
            );
        }
        assert!(checked_reply(&web, json!({"id":ENTRY.to_lowercase()})).is_none());
        for replayed in [false, true] {
            let receipt = json!({"status":200,"result":null,"replayed":replayed});
            assert_eq!(checked_reply(&mobile, receipt).is_some(), replayed);
        }
    }

    #[tokio::test]
    async fn retained_conflicts_require_the_corresponding_patch_field() {
        for mobile in [false, true] {
            let hidden = json!({"code":"hidden_by_admin"});
            let stale = json!({"code":"version_conflict"});
            for data in [json!({"liked":false}), json!({"visibility":"private"})] {
                let cmd = parse(mobile, data).unwrap();
                assert!(checked_reply(&cmd, hidden.clone()).is_none());
                assert!(checked_reply(&cmd, stale.clone()).is_none());
            }
            for visibility in ["followers", "public"] {
                let cmd = parse(
                    mobile,
                    json!({"visibility":visibility,"expectedVersion":i32::MAX}),
                )
                .unwrap();
                for conflict in [hidden.clone(), stale.clone()] {
                    expect_json(
                        checked_reply(&cmd, conflict.clone()).unwrap(),
                        409,
                        conflict,
                    )
                    .await;
                }
                assert!(
                    checked_reply(&cmd, json!({"code":"hidden_by_admin","extra":null})).is_none()
                );
            }
        }
    }

    #[tokio::test]
    async fn only_exact_retained_claims_can_hand_off() {
        for mobile in [false, true] {
            let cmd = parse(mobile, json!({"rating":5,"expectedVersion":1})).unwrap();
            let reply = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
            assert_eq!(reply.status(), 204);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
            for bad in [
                json!({"code":"unexecuted","extra":null}),
                json!({"code":"version_conflict","extra":null}),
                json!({"code":"not_found"}),
                json!({}),
                Value::Null,
            ] {
                assert!(checked_reply(&cmd, bad).is_none());
            }
            for (sql, status, code) in [
                (Some("K0001"), 409, "replay"),
                (Some("K0004"), 404, "not_found"),
                (Some("22023"), 400, "invalid"),
                (Some("K0003"), 500, "internal_error"),
                (Some("K0007"), 500, "internal_error"),
                (Some("22003"), 500, "internal_error"),
                (Some("57014"), 500, "internal_error"),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(sql, mobile), status, json!({"code":code})).await;
            }
        }
        expect_json(
            checked_reply(
                &parse(true, json!({"liked":true})).unwrap(),
                json!({"code":"not_added"}),
            )
            .unwrap(),
            409,
            json!({"code":"not_added"}),
        )
        .await;
        assert!(
            checked_reply(
                &parse(false, json!({"liked":true})).unwrap(),
                json!({"code":"not_added"})
            )
            .is_none()
        );
        expect_json(
            failure(Some("K0006"), true),
            500,
            json!({"code":"internal_error"}),
        )
        .await;
        expect_json(
            failure(Some("K0002"), false),
            500,
            json!({"code":"internal_error"}),
        )
        .await;
        expect_json(
            failure(Some("K0002"), true),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_bounded_patches_with_raw_uuids_reach_the_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(KEY).unwrap(),
        }));
        for mobile in [false, true] {
            let body = envelope(mobile, json!({"rating":null})).to_string();
            let room = 8192 - body.len();
            let target = if mobile { TITLE } else { ENTRY };
            for (verb, id, padding, status) in [
                ("POST", target.to_owned(), 0, 405),
                ("PUT", target.to_owned(), 0, 405),
                ("DELETE", target.to_owned(), 0, 405),
                ("PATCH", target.replace('-', ""), 0, 400),
                ("PATCH", ENTRY.replacen('7', "%37", 1), 0, 400),
                ("PATCH", ENTRY.replace("5412", "9412"), 0, 400),
                ("PATCH", target.to_owned(), room + 1, 413),
                ("PATCH", target.to_owned(), room, 500),
                ("PATCH", target.to_lowercase(), 0, 500),
            ] {
                let req = Request::builder()
                    .method(verb)
                    .uri(path(mobile).to_string().replace(target, &id))
                    .body(Body::from(format!("{body}{}", " ".repeat(padding))))
                    .unwrap();
                let reply = app.clone().oneshot(req).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
