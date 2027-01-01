//! The app's routine deletes and copies. The caller reloads copies after commit.
//! Provider routines and copies requiring exercise resolution are handed off.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{
    database::{BUSY, PREPARE, state},
    mobile_key, parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    id: Option<String>,
    key: String,
    hash: String,
}

struct Command {
    action: &'static str,
    source_id: Uuid,
    new_id: Option<Uuid>,
    key: Uuid,
    hash: String,
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Use the original path without percent-decoding the source ID.
    let target = uri.path().strip_prefix("/api/v1/fitness/routines/")?;
    // Struct decoding catches duplicate fields but accepts positional arrays
    // and treats explicit null as omission. Check the object shape too.
    let Envelope { id, key, hash } = serde_json::from_slice(body).ok()?;
    let raw: Value = serde_json::from_slice(body).ok()?;
    if raw.as_object()?.values().any(Value::is_null) {
        return None;
    }
    let (action, source_id, new_id) = match (method.as_str(), id) {
        ("DELETE", None) => ("delete", parse_uuid(target)?, None),
        ("POST", Some(raw)) => {
            let source = parse_uuid(target.strip_suffix("/duplicate")?)?;
            let id = parse_uuid(&raw)?;
            if id.to_string() != raw || id.get_version() != Some(Version::Random) {
                return None;
            }
            ("duplicate", source, Some(id))
        }
        _ => return None,
    };
    let key = mobile_key(&key, &hash)?;
    Some(Command {
        action,
        source_id,
        new_id,
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private routine mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let replayed = value["replayed"].as_bool()?;
    let expected = match cmd.new_id {
        None => json!({"status":204,"result":null,"replayed":replayed}),
        Some(id) => json!({"status":201,"result":{"id":id},"replayed":replayed}),
    };
    (value == expected).then(|| Json(value).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return failure(state(&e).as_deref()),
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_routine($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.source_id)
    .bind(cmd.new_id)
    .bind(cmd.key)
    .bind(&cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    // A handoff also commits the operation claim. Never signal one when
    // the result is malformed or the transaction outcome is uncertain.
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = state(&error);
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    if let Err(e) = tx.commit().await {
        return failure(state(&e).as_deref());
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

    const SOURCE: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const DEST: &str = "d4f20b38-a1c8-403f-acf2-71c69afd019e";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn routes() -> axum::Router<PgPool> {
        use axum::{
            Router,
            extract::DefaultBodyLimit,
            routing::{delete, post},
        };

        Router::new()
            .route("/api/v1/fitness/routines/{id}", delete(write))
            .route("/api/v1/fitness/routines/{id}/duplicate", post(write))
            .layer(DefaultBodyLimit::max(8192))
    }

    fn template(duplicate: bool) -> &'static str {
        if duplicate {
            "/api/v1/fitness/routines/{id}/duplicate"
        } else {
            "/api/v1/fitness/routines/{id}"
        }
    }

    fn method(duplicate: bool) -> Method {
        if duplicate {
            Method::POST
        } else {
            Method::DELETE
        }
    }

    fn envelope(duplicate: bool) -> Value {
        let mut value = json!({"key":KEY,"hash":"a9".repeat(32)});
        if duplicate {
            value["id"] = json!(DEST);
        }
        value
    }

    fn parse(duplicate: bool, raw: &str) -> Option<Command> {
        let path = template(duplicate).replace("{id}", SOURCE);
        let uri = format!("{path}?id={KEY}").parse().unwrap();
        command(&method(duplicate), &uri, raw.as_bytes())
    }

    #[test]
    fn binds_only_the_signed_source_and_route_specific_fields() {
        for duplicate in [false, true] {
            let raw = envelope(duplicate).to_string();
            let cmd = parse(duplicate, &raw).unwrap();
            assert_eq!(cmd.action, if duplicate { "duplicate" } else { "delete" });
            assert_eq!(cmd.source_id.to_string(), SOURCE.to_lowercase());
            assert_eq!(cmd.new_id, duplicate.then(|| parse_uuid(DEST).unwrap()));
            assert_eq!(cmd.key, parse_uuid(KEY).unwrap());
            assert_eq!(cmd.hash, "a9".repeat(32));
            assert!(parse(!duplicate, &raw).is_none());
        }
        let same_id = SOURCE.to_lowercase();
        let mut mobile = envelope(true);
        mobile["id"] = json!(same_id);
        assert!(parse(true, &mobile.to_string()).is_none());
    }

    #[test]
    fn rejects_nulls_arrays_duplicates_and_unknown_or_missing_fields() {
        for duplicate in [false, true] {
            let valid = envelope(duplicate);
            let reject = |raw: &str| assert!(parse(duplicate, raw).is_none(), "{raw}");
            for raw in ["", "null", "[]", "{}{}", "false", r#"{"id":null}"#] {
                reject(raw);
            }
            for field in ["id", "key", "hash", "sourceId", "userId", "action", "data"] {
                let mut body = valid.clone();
                body[field] = Value::Null;
                reject(&body.to_string());
                if let Some(value) = valid.get(field) {
                    body.as_object_mut().unwrap().remove(field);
                    reject(&body.to_string());
                    reject(&format!(
                        r#"{{"{field}":{value},{}"#,
                        &valid.to_string()[1..]
                    ));
                } else {
                    body[field] = json!(KEY);
                    reject(&body.to_string());
                }
            }
        }
        assert!(parse(true, &json!([DEST]).to_string()).is_none());
        assert!(parse(true, &json!([DEST, KEY, "a9".repeat(32)]).to_string()).is_none());
        let escaped = format!(
            r#"{{"id":"{DEST}","\u0069d":"{DEST}","key":"{KEY}","hash":"{}"}}"#,
            "a9".repeat(32)
        );
        assert!(parse(true, &escaped).is_none());
    }

    #[test]
    fn checks_normalized_destinations_and_mobile_credentials() {
        for bad in [
            DEST.to_uppercase(),
            DEST.replace('-', ""),
            DEST.replace("403f", "903f"),
            DEST.replace("acf2", "ccf2"),
        ] {
            let mut body = envelope(true);
            body["id"] = json!(bad);
            assert!(parse(true, &body.to_string()).is_none());
        }
        for duplicate in [false, true] {
            for (field, bad) in [
                ("key", KEY.replace('-', "")),
                ("key", KEY.replace("509C", "909C")),
                ("hash", "a".repeat(63)),
                ("hash", "a".repeat(65)),
                ("hash", "A".repeat(64)),
                ("hash", "g".repeat(64)),
            ] {
                let mut body = envelope(duplicate);
                body[field] = json!(bad);
                assert!(parse(duplicate, &body.to_string()).is_none());
            }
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
    async fn requires_exact_action_specific_receipts() {
        for duplicate in [false, true] {
            let mobile = parse(duplicate, &envelope(duplicate).to_string()).unwrap();
            for replayed in [false, true] {
                let (answer, receipt) = if duplicate {
                    (
                        json!({"id":DEST,"replayed":replayed}),
                        json!({"status":201,"result":{"id":DEST},"replayed":replayed}),
                    )
                } else {
                    (
                        json!({"id":SOURCE.to_lowercase()}),
                        json!({"status":204,"result":null,"replayed":replayed}),
                    )
                };
                expect_json(
                    checked_reply(&mobile, receipt.clone()).unwrap(),
                    200,
                    receipt.clone(),
                )
                .await;
                assert!(checked_reply(&mobile, answer.clone()).is_none());
                for field in receipt.as_object().unwrap().keys() {
                    let mut missing = receipt.clone();
                    missing.as_object_mut().unwrap().remove(field);
                    assert!(checked_reply(&mobile, missing).is_none());
                }
                for (field, bad) in [
                    (
                        "id",
                        json!(if duplicate {
                            SOURCE.to_lowercase()
                        } else {
                            DEST.to_owned()
                        }),
                    ),
                    (
                        "id",
                        json!(if duplicate {
                            DEST.to_uppercase()
                        } else {
                            SOURCE.to_owned()
                        }),
                    ),
                    ("status", json!(if duplicate { 204 } else { 201 })),
                    ("status", json!("201")),
                    ("result", json!({"id":SOURCE.to_lowercase()})),
                    ("result", json!({"id":DEST.to_uppercase()})),
                    ("result", json!({"id":DEST,"extra":null})),
                    ("extra", Value::Null),
                    ("replayed", json!(1)),
                ] {
                    let mut invalid = receipt.clone();
                    invalid[field] = bad;
                    assert!(checked_reply(&mobile, invalid).is_none());
                }
                if duplicate {
                    assert!(
                        checked_reply(
                            &mobile,
                            json!({"status":201,"result":null,"replayed":replayed})
                        )
                        .is_none()
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn only_the_exact_handoff_marker_allows_bun_to_continue() {
        for duplicate in [false, true] {
            let cmd = parse(duplicate, &envelope(duplicate).to_string()).unwrap();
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
        for (state, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0004"), 404, "not_found"),
            (Some("22023"), 400, "bad_request"),
            (Some("K0007"), 500, "internal_error"),
            (Some(BUSY), 503, BUSY),
            (None, 500, "internal_error"),
        ] {
            expect_json(failure(state), status, json!({"code":code})).await;
        }
        for (state, code) in [("K0002", "idempotency_key_reused"), ("K0003", "id_taken")] {
            expect_json(failure(Some(state)), 409, json!({"code":code})).await;
        }
    }

    #[tokio::test]
    async fn only_bounded_requests_with_raw_uuid_paths_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid(DEST).unwrap(),
            }))
            .layer(middleware::from_fn(crate::tests::matched_route));
        for duplicate in [false, true] {
            let route = template(duplicate);
            let body = envelope(duplicate).to_string();
            let room = 8192 - body.len();
            let verb = method(duplicate);
            for (method, id, padding, status) in [
                (method(!duplicate), SOURCE.to_owned(), 0, 405),
                (verb.clone(), SOURCE.replace('-', ""), 0, 400),
                (verb.clone(), SOURCE.replacen('7', "%37", 1), 0, 400),
                (verb.clone(), SOURCE.replace("5412", "9412"), 0, 400),
                (verb.clone(), SOURCE.to_owned(), room + 1, 413),
                (verb.clone(), SOURCE.to_owned(), room, 500),
                (verb, SOURCE.to_lowercase(), 0, 500),
            ] {
                let request = Request::builder()
                    .method(method)
                    .uri(route.replace("{id}", &id))
                    .body(Body::from(format!("{body}{}", " ".repeat(padding))))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status(), status);
                assert_eq!(reply.headers()["x-kamille-route"], route);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
