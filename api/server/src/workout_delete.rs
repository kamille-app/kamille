//! The app discards live drafts or soft-deletes saved workouts. The worker
//! handles imported activities and cancellation of any pending Hevy export.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::{BUSY, PREPARE, state},
    mobile_key, parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    key: String,
    hash: String,
}

struct Command {
    kind: &'static str,
    id: Uuid,
    key: Uuid,
    hash: String,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Read the path directly, without percent-decoding the target.
    let (prefix, target) = uri.path().rsplit_once('/')?;
    let kind = match prefix {
        "/api/v1/fitness/live-workout" => "live",
        "/api/v1/fitness/workouts" => "saved",
        _ => return None,
    };
    let id = parse_uuid(target)?;
    if kind == "live" && (id.is_nil() || id.is_max()) {
        return None;
    }

    // Serde also accepts positional arrays for structs. Require an object
    // and decode from the original bytes so duplicate fields are rejected.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Envelope { key, hash } = serde_json::from_slice(body).ok()?;
    let key = mobile_key(&key, &hash)?;
    Some(Command {
        kind,
        id,
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private workout deletion failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn checked_reply(value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let replayed = value["replayed"].as_bool()?;
    (value == json!({"status":204,"result":null,"replayed":replayed}))
        .then(|| Json(value).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&uri, &body) else {
        return failure(Some("22023"));
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return failure(state(&e).as_deref()),
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_delete_workout($1,$2,$3,$4,$5,$6)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.kind)
    .bind(cmd.id)
    .bind(cmd.key)
    .bind(&cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    let reply = match result {
        Ok(value) => checked_reply(value),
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
    // A handoff retains the operation claim too. Never let Bun continue
    // when the outcome of the commit is unknown.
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
        http::{Method, Request},
        middleware,
    };
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";
    const ROUTES: [(&str, &str); 2] = [
        ("/api/v1/fitness/live-workout/{id}", "live"),
        ("/api/v1/fitness/workouts/{id}", "saved"),
    ];

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, extract::DefaultBodyLimit, routing::delete};

        Router::new()
            .route("/api/v1/fitness/live-workout/{id}", delete(write))
            .route("/api/v1/fitness/workouts/{id}", delete(write))
            .layer(DefaultBodyLimit::max(8192))
    }

    fn envelope() -> Value {
        json!({"key":KEY,"hash":"a9".repeat(32)})
    }

    fn parse(route: &str, id: &str, raw: &str) -> Option<Command> {
        let path = route.replace("{id}", id);
        let uri = format!("{path}?id={KEY}&kind=other").parse().unwrap();
        command(&uri, raw.as_bytes())
    }

    #[test]
    fn signed_path_selects_the_target_and_kind() {
        for (route, kind) in ROUTES {
            let raw = envelope().to_string();
            let cmd = parse(route, ID, &raw).unwrap();
            assert_eq!(cmd.kind, kind);
            assert_eq!(cmd.id.to_string(), ID.to_lowercase());
            assert_eq!(cmd.key, parse_uuid(KEY).unwrap());
            assert_eq!(cmd.hash, "a9".repeat(32));
            assert!(parse(route, ID, "{}").is_none());

            for id in [Uuid::nil(), Uuid::max()] {
                assert_eq!(
                    parse(route, &id.to_string(), &raw).is_some(),
                    kind == "saved"
                );
                let mut body = envelope();
                body["key"] = json!(id);
                assert_eq!(parse(route, ID, &body.to_string()).unwrap().key, id);
            }
        }
    }

    #[test]
    fn requires_exact_objects_and_valid_mobile_credentials() {
        for (route, _) in ROUTES {
            let reject = |raw: &str| assert!(parse(route, ID, raw).is_none(), "{raw}");
            for raw in [
                "",
                "null",
                "[]",
                "{}{}",
                "false",
                &json!([KEY, "a9".repeat(32)]).to_string(),
            ] {
                reject(raw);
            }
            for field in ["userId", "id", "workoutId", "kind", "version", "data"] {
                let mut body = envelope();
                body[field] = json!(ID);
                reject(&body.to_string());
            }
            for field in ["key", "hash"] {
                let mut body = envelope();
                body[field] = Value::Null;
                reject(&body.to_string());
                body.as_object_mut().unwrap().remove(field);
                reject(&body.to_string());
                let valid = envelope();
                reject(&format!(
                    r#"{{"{field}":{},{}"#,
                    valid[field],
                    &valid.to_string()[1..]
                ));
            }
            for (field, bad) in [
                ("key", KEY.replace('-', "")),
                ("key", KEY.replace("509C", "909C")),
                ("key", KEY.replace("B385", "C385")),
                ("hash", "a".repeat(63)),
                ("hash", "a".repeat(65)),
                ("hash", "A".repeat(64)),
                ("hash", "g".repeat(64)),
            ] {
                let mut body = envelope();
                body[field] = json!(bad);
                reject(&body.to_string());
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
    async fn success_requires_the_exact_receipt() {
        for replayed in [false, true] {
            let valid = json!({"status":204,"result":null,"replayed":replayed});
            expect_json(checked_reply(valid.clone()).unwrap(), 200, valid.clone()).await;
            assert!(checked_reply(json!({"id":ID.to_lowercase()})).is_none());
            for field in valid.as_object().unwrap().keys() {
                let mut missing = valid.clone();
                missing.as_object_mut().unwrap().remove(field);
                assert!(checked_reply(missing).is_none());
            }
            for (field, bad) in [
                ("id", json!(ID)),
                ("id", json!(KEY.to_lowercase())),
                ("status", json!(200)),
                ("status", json!("204")),
                ("result", json!({"id":ID.to_lowercase()})),
                ("replayed", json!(1)),
                ("extra", Value::Null),
                ("code", json!("unexecuted")),
            ] {
                let mut invalid = valid.clone();
                invalid[field] = bad;
                assert!(checked_reply(invalid).is_none());
            }
        }
    }

    #[tokio::test]
    async fn only_the_exact_handoff_marker_allows_bun_to_continue() {
        for bad in [
            Value::Null,
            json!({}),
            json!({"code":"unexecuted","extra":null}),
            json!({"code":"not_found"}),
            json!({"unexecuted":true}),
        ] {
            assert!(checked_reply(bad).is_none());
        }
        let reply = checked_reply(json!({"code":"unexecuted"})).unwrap();
        assert_eq!(reply.status(), 204);
        assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
        assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
        for (state, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0004"), 404, "not_found"),
            (Some("22023"), 400, "bad_request"),
            (Some("K0003"), 500, "internal_error"),
            (Some("K0007"), 500, "internal_error"),
            (Some(BUSY), 503, BUSY),
            (None, 500, "internal_error"),
        ] {
            expect_json(failure(state), status, json!({"code":code})).await;
        }
        expect_json(
            failure(Some("K0002")),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_bounded_deletes_with_raw_uuid_paths_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid("d4f20b38-a1c8-403f-acf2-71c69afd019e").unwrap(),
            }))
            .layer(middleware::from_fn(crate::tests::matched_route));
        for (route, _) in ROUTES {
            let body = envelope().to_string();
            let room = 8192 - body.len();
            for (method, id, padding, status) in [
                (Method::POST, ID.to_owned(), 0, 405),
                (Method::DELETE, ID.replace('-', ""), 0, 400),
                (Method::DELETE, ID.replacen('7', "%37", 1), 0, 400),
                (Method::DELETE, ID.replace("5412", "9412"), 0, 400),
                (Method::DELETE, ID.replace("A882", "C882"), 0, 400),
                (Method::DELETE, ID.to_owned(), room + 1, 413),
                (Method::DELETE, ID.to_owned(), room, 500),
                (Method::DELETE, ID.to_lowercase(), 0, 500),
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
