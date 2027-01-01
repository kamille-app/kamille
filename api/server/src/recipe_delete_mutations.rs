//! Delete a recipe without a photo. SQL retains the operation claim when
//! Bun must handle file references and erasure in its own transaction.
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
struct Web {
    data: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mobile {
    data: Value,
    key: String,
    hash: String,
}

struct Command {
    id: Uuid,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Match the path verbatim, without decoding or consulting the query.
    let (target, mobile) = match uri.path().strip_prefix("/api/v1/nutrition/recipes/") {
        Some(id) => (id, true),
        None => (uri.path().strip_prefix("/api/recipes/")?, false),
    };
    let id = parse_uuid(target)?;

    // Serde accepts positional arrays for structs. Require an object and decode
    // the original bytes so repeated fields (including escaped names) fail.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (data, key, hash) = if mobile {
        let Mobile { data, key, hash } = serde_json::from_slice(body).ok()?;
        (data, Some(mobile_key(&key, &hash)?), Some(hash))
    } else {
        let Web { data } = serde_json::from_slice(body).ok()?;
        (data, None, None)
    };
    data.as_object()?
        .is_empty()
        .then_some(Command { id, key, hash })
}

fn failure(code: Option<&str>, mobile: bool) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private recipe deletion failed"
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
    let expected = if cmd.key.is_some() {
        let replayed = value["replayed"].as_bool()?;
        json!({"status":204,"result":null,"replayed":replayed})
    } else {
        json!({"id":cmd.id})
    };
    (value == expected).then(|| Json(value).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&uri, &body) else {
        return failure(Some("22023"), false);
    };
    let mobile = cmd.key.is_some();
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return failure(state(&e).as_deref(), mobile),
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_delete_recipe($1,$2,$3,$4,$5)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(cmd.id)
            .bind(cmd.key)
            .bind(cmd.hash.as_deref())
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;

    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = state(&error);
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
    // A handoff retains the operation claim too. Never let Bun continue
    // when the outcome of the commit is unknown.
    if let Err(e) = tx.commit().await {
        return failure(state(&e).as_deref(), mobile);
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

    const ID: &str = "7B99e94A-E9fD-5412-A882-9719e66841CE";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";
    const ROUTES: [(&str, bool); 2] = [
        ("/api/recipes/{id}", false),
        ("/api/v1/nutrition/recipes/{id}", true),
    ];

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, extract::DefaultBodyLimit, routing::delete};

        Router::new()
            .route("/api/recipes/{id}", delete(write))
            .route("/api/v1/nutrition/recipes/{id}", delete(write))
            .layer(DefaultBodyLimit::max(8192))
    }

    fn envelope(mobile: bool) -> Value {
        if mobile {
            json!({"data":{},"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":{}})
        }
    }

    fn parse(route: &str, id: &str, raw: &str) -> Option<Command> {
        let path = route.replace("{id}", id);
        let uri = format!("{path}?id={KEY}&expectedVersion=2&hash=wrong")
            .parse()
            .unwrap();
        command(&uri, raw.as_bytes())
    }

    #[test]
    fn signed_path_selects_the_recipe_and_client() {
        for (route, mobile) in ROUTES {
            let raw = envelope(mobile).to_string();
            let cmd = parse(route, ID, &raw).unwrap();
            assert_eq!(cmd.id.to_string(), ID.to_lowercase());
            assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
            assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
            assert!(parse(route, ID, &envelope(!mobile).to_string()).is_none());
            for id in [Uuid::nil(), Uuid::max()] {
                assert_eq!(parse(route, &id.to_string(), &raw).unwrap().id, id);
                if mobile {
                    let mut body = envelope(true);
                    body["key"] = json!(id);
                    assert_eq!(parse(route, ID, &body.to_string()).unwrap().key, Some(id));
                }
            }
            for id in [String::new(), format!("{ID}/copy"), format!("{ID}/")] {
                assert!(parse(route, &id, &raw).is_none());
            }
        }
    }

    #[test]
    fn requires_exact_envelopes_and_empty_object_data() {
        for (route, mobile) in ROUTES {
            let reject = |raw: &str| assert!(parse(route, ID, raw).is_none(), "{raw}");
            let valid = envelope(mobile);
            let raw = valid.to_string();
            for bad in [
                "",
                "null",
                "[]",
                "{}",
                "[{}]",
                &format!("{raw}{{}}"),
                &json!([{}, KEY, valid["hash"]]).to_string(),
            ] {
                reject(bad);
            }
            for field in [
                "userId",
                "id",
                "recipeId",
                "version",
                "expectedVersion",
                "photoFileId",
            ] {
                let mut body = valid.clone();
                body[field] = json!(ID);
                reject(&body.to_string());
                let mut body = valid.clone();
                body["data"][field] = json!(ID);
                reject(&body.to_string());
            }
            for data in [json!([]), json!([{}]), json!(""), json!(false), json!(0)] {
                let mut body = valid.clone();
                body["data"] = data;
                reject(&body.to_string());
            }
            for (field, escaped) in [
                ("data", r#"\u0064ata"#),
                ("key", r#"\u006bey"#),
                ("hash", r#"\u0068ash"#),
            ] {
                let mut body = valid.clone();
                body[field] = Value::Null;
                reject(&body.to_string());
                if valid.get(field).is_some() {
                    body.as_object_mut().unwrap().remove(field);
                    reject(&body.to_string());
                    for name in [field, escaped] {
                        reject(&format!(r#"{{"{name}":{},{}"#, valid[field], &raw[1..]));
                    }
                }
            }
        }
    }

    #[test]
    fn requires_uuid_key_and_lowercase_hex_hash_on_mobile() {
        for (field, bad) in [
            ("key", KEY.replace('-', "")),
            ("key", KEY.replace("509C", "909C")),
            ("key", KEY.replace("B385", "C385")),
            ("hash", "a".repeat(63)),
            ("hash", "a".repeat(65)),
            ("hash", "A".repeat(64)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = envelope(true);
            body[field] = json!(bad);
            assert!(parse("/api/v1/nutrition/recipes/{id}", ID, &body.to_string()).is_none());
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
    async fn success_requires_the_canonical_target_or_exact_mobile_receipt() {
        for (route, mobile) in ROUTES {
            let cmd = parse(route, ID, &envelope(mobile).to_string()).unwrap();
            for replayed in [false, true] {
                let web = json!({"id":ID.to_lowercase()});
                let receipt = json!({"status":204,"result":null,"replayed":replayed});
                let (valid, other) = if mobile {
                    (receipt, web)
                } else {
                    (web, receipt)
                };
                expect_json(
                    checked_reply(&cmd, valid.clone()).unwrap(),
                    200,
                    valid.clone(),
                )
                .await;
                assert!(checked_reply(&cmd, other).is_none());
                for field in valid.as_object().unwrap().keys() {
                    let mut missing = valid.clone();
                    missing.as_object_mut().unwrap().remove(field);
                    assert!(checked_reply(&cmd, missing).is_none());
                }
                for (field, bad) in [
                    ("id", json!(ID)),
                    ("id", json!(KEY.to_lowercase())),
                    ("status", json!(200)),
                    ("status", json!("204")),
                    ("result", json!({"id":ID.to_lowercase()})),
                    ("replayed", json!(1)),
                    ("erasingFiles", json!(0)),
                    ("extra", Value::Null),
                    ("code", json!("unexecuted")),
                ] {
                    let mut invalid = valid.clone();
                    invalid[field] = bad;
                    assert!(checked_reply(&cmd, invalid).is_none());
                }
            }
        }
    }

    #[tokio::test]
    async fn only_the_exact_handoff_marker_allows_bun_to_continue() {
        for (route, mobile) in ROUTES {
            let cmd = parse(route, ID, &envelope(mobile).to_string()).unwrap();
            for bad in [
                Value::Null,
                json!({}),
                json!({"code":"unexecuted","extra":null}),
                json!({"code":"not_found"}),
                json!({"code":"K0007"}),
                json!({"code":"unexecuted","replayed":false}),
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
                (Some(BUSY), 503, BUSY),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(state, mobile), status, json!({"code":code})).await;
            }
        }
        expect_json(
            failure(Some("K0002"), true),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
        expect_json(
            failure(Some("K0002"), false),
            500,
            json!({"code":"internal_error"}),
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
        for (route, mobile) in ROUTES {
            let body = envelope(mobile).to_string();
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
