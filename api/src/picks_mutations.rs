//! Web orders shelf entries. Mobile orders titles, which SQL resolves under
//! the shelf lock after checking for a replay. Bun reloads the public answer.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::put,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

const WEB: &str = "/api/watching/favourites";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/watching/favourites", put(write))
        .route("/api/v1/watching/top-picks/{kind}", put(write))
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
    kind: String,
    entry_ids: Option<Vec<String>>,
    title_ids: Option<Vec<String>>,
}

struct Command {
    kind: String,
    ids: Vec<Uuid>,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Require objects and reject explicit nulls. Decode the original bytes
    // again so duplicate fields cannot hide behind a last-value-wins map.
    let raw: Value = serde_json::from_slice(body).ok()?;
    for object in [&raw, raw.get("data")?] {
        if object.as_object()?.values().any(Value::is_null) {
            return None;
        }
    }
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    if !matches!(data.kind.as_str(), "movie" | "tv") {
        return None;
    }
    let (picks, key) = if uri.path() == WEB {
        if key.is_some() || hash.is_some() || data.title_ids.is_some() {
            return None;
        }
        (data.entry_ids?, None)
    } else {
        let kind = uri.path().strip_prefix("/api/v1/watching/top-picks/")?;
        let digest = hash.as_deref()?;
        if kind != data.kind
            || data.entry_ids.is_some()
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        (data.title_ids?, Some(parse_uuid(&key?)?))
    };
    if picks.len() > 4 {
        return None;
    }
    let mut ids = Vec::with_capacity(picks.len());
    for raw in picks {
        let id = parse_uuid(&raw)?;
        if id.to_string() != raw || ids.contains(&id) {
            return None;
        }
        ids.push(id);
    }
    Some(Command {
        kind: data.kind,
        ids,
        key,
        hash,
    })
}

fn failure(code: Option<&str>, mobile: bool) -> Response {
    let (status, reason) = match code {
        // Only a rolled-back mobile write may run again in Bun.
        Some("K0007") if mobile => {
            return (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response();
        }
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") if !mobile => (StatusCode::NOT_FOUND, "not_found"),
        Some("23505") if !mobile => (StatusCode::CONFLICT, "position_taken"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private top picks mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn response(result: Result<Value, sqlx::Error>, mobile: bool) -> Response {
    let value = match result {
        Ok(value) => value,
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            return failure(code.as_deref(), mobile);
        }
    };
    let valid = if mobile {
        value["replayed"].as_bool().is_some_and(|replayed| {
            value == json!({"status":200,"result":null,"replayed":replayed})
        })
    } else {
        value == json!({"saved":true})
    };
    if !valid {
        return failure(None, mobile);
    }
    Json(value).into_response()
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if headers.contains_key("x-kamille-write") {
        return failure(Some("22023"), false);
    }
    let Some(cmd) = command(&uri, &body) else {
        return failure(Some("22023"), false);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_top_picks($1, $2, $3, $4, $5, $6)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.kind)
    .bind(cmd.ids)
    .bind(cmd.key)
    .bind(cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    response(result, cmd.key.is_some())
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

    const MOBILE: &str = "/api/v1/watching/top-picks/movie";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";
    const IDS: [&str; 5] = [
        "fa36f8d6-ead8-47ad-a9be-1088ec738a10",
        "8cd0b0fc-28da-452a-8a47-91c863d10a12",
        "7b99e94a-e9fd-4412-a882-9719e66841ce",
        "d4f20b38-a1c8-403f-acf2-71c69afd019e",
        "0f32b62f-c880-492b-81e9-65bc9dd6046b",
    ];

    fn web(kind: &str, ids: Value) -> Value {
        json!({"data":{"kind":kind,"entryIds":ids}})
    }

    fn mobile(kind: &str, ids: Value) -> Value {
        json!({"data":{"kind":kind,"titleIds":ids},"key":KEY,"hash":"9a".repeat(32)})
    }

    fn parse(path: &str, body: &Value) -> Option<Command> {
        command(&path.parse().unwrap(), body.to_string().as_bytes())
    }

    #[test]
    fn preserves_order_and_empty_clears_for_each_kind_and_client() {
        for kind in ["movie", "tv"] {
            let path = format!("/api/v1/watching/top-picks/{kind}?kind=other");
            for len in 0..=4 {
                let picks = &IDS[..len];
                let expected: Vec<_> = picks.iter().map(|s| parse_uuid(s).unwrap()).collect();
                let browser = parse(WEB, &web(kind, json!(picks))).unwrap();
                assert_eq!(browser.kind, kind);
                assert_eq!(browser.ids, expected);
                assert!(browser.key.is_none() && browser.hash.is_none());
                let app = parse(&path, &mobile(kind, json!(picks))).unwrap();
                assert_eq!(app.kind, kind);
                assert_eq!(app.ids, expected);
                assert_eq!(app.key, parse_uuid(KEY));
                assert_eq!(app.hash, Some("9a".repeat(32)));
            }
        }
    }

    #[test]
    fn rejects_bad_lists_and_nonliteral_or_mismatched_kinds() {
        for ids in [
            json!(IDS),
            json!([IDS[0], IDS[0]]),
            json!([IDS[0].to_uppercase()]),
            json!([IDS[0], IDS[0].to_uppercase()]),
            json!([IDS[1].replace('-', "")]),
            json!(["bad"]),
            json!([null]),
            json!(IDS[1]),
            Value::Null,
        ] {
            assert!(parse(WEB, &web("movie", ids.clone())).is_none());
            assert!(parse(MOBILE, &mobile("movie", ids)).is_none());
        }
        for kind in ["", "Movie", "show", "%6dovie", "tv%2Fmovie"] {
            let path = format!("/api/v1/watching/top-picks/{kind}");
            assert!(parse(WEB, &web(kind, json!([]))).is_none());
            assert!(parse(&path, &mobile(kind, json!([]))).is_none());
            assert!(parse(&path, &mobile("movie", json!([]))).is_none());
        }
        assert!(parse(MOBILE, &mobile("tv", json!([]))).is_none());
    }

    #[test]
    fn requires_exact_objects_and_client_specific_fields_once() {
        for (path, body, field, other) in [
            (WEB, web("movie", json!([])), "entryIds", "titleIds"),
            (MOBILE, mobile("movie", json!([])), "titleIds", "entryIds"),
        ] {
            for name in ["kind", field] {
                let mut missing = body.clone();
                missing["data"].as_object_mut().unwrap().remove(name);
                assert!(parse(path, &missing).is_none());
                missing["data"][other] = json!([]);
                assert!(parse(path, &missing).is_none());
            }
            for value in [json!([]), Value::Null] {
                let mut extra = body.clone();
                extra["data"][other] = value;
                assert!(parse(path, &extra).is_none());
            }
            let raw = body.to_string();
            for invalid in [
                raw.replace(r#""kind":"#, r#""kind":"tv","kind":"#),
                raw.replace(r#""data":"#, r#""data":{},"data":"#),
                raw.replace(r#""kind":"#, r#""userId":"other","kind":"#),
                raw.replacen('{', r#"{"operationId":"other","#, 1),
                raw.replace(&body["data"].to_string(), r#"["movie",[],null]"#),
                format!(r#"[{},null,null]"#, body["data"]),
            ] {
                assert!(command(&path.parse().unwrap(), invalid.as_bytes()).is_none());
            }
            for name in ["key", "hash"] {
                let mut invalid = body.clone();
                invalid[name] = Value::Null;
                assert!(parse(path, &invalid).is_none());
                if path == MOBILE {
                    invalid.as_object_mut().unwrap().remove(name);
                    assert!(parse(path, &invalid).is_none());
                }
            }
        }
        let mut browser = mobile("movie", json!([]));
        browser["data"] = web("movie", json!([]))["data"].clone();
        assert!(parse(WEB, &browser).is_none());
        assert!(parse(MOBILE, &browser).is_none());
        for (field, value) in [
            ("key", "bad".to_owned()),
            ("hash", "a".repeat(63)),
            ("hash", "a".repeat(65)),
            ("hash", "A".repeat(64)),
            ("hash", "g".repeat(64)),
        ] {
            let mut app = mobile("movie", json!([]));
            app[field] = json!(value);
            assert!(parse(MOBILE, &app).is_none());
        }
    }

    async fn assert_json(reply: Response, status: u16, body: Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        assert_eq!(
            to_bytes(reply.into_body(), 1024).await.unwrap(),
            body.to_string()
        );
    }

    #[tokio::test]
    async fn only_accepts_exact_saved_or_mobile_receipts() {
        let saved = json!({"saved":true});
        assert_json(response(Ok(saved.clone()), false), 200, saved.clone()).await;
        for replayed in [false, true] {
            let receipt = json!({"status":200,"result":null,"replayed":replayed});
            assert_json(response(Ok(receipt.clone()), true), 200, receipt).await;
        }
        for (app, value) in [
            (false, json!({"saved":false})),
            (false, json!({"saved":true,"extra":null})),
            (false, json!({"status":200,"result":null,"replayed":false})),
            (true, saved),
            (true, json!({"status":200,"result":null,"replayed":0})),
            (true, json!({"status":201,"result":null,"replayed":true})),
            (true, json!({"status":200,"replayed":true})),
            (true, json!({"status":200,"result":{},"replayed":true})),
            (
                true,
                json!({"status":200,"result":null,"replayed":true,"extra":1}),
            ),
            (false, json!({"code":"unexecuted"})),
            (true, json!({"code":"unexecuted"})),
        ] {
            assert_json(
                response(Ok(value), app),
                500,
                json!({"code":"internal_error"}),
            )
            .await;
        }
    }

    #[tokio::test]
    async fn only_mobile_rollback_signals_a_handoff() {
        let reply = failure(Some("K0007"), true);
        assert_eq!(reply.status(), 204);
        assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
        assert!(to_bytes(reply.into_body(), 1024).await.unwrap().is_empty());
        for (app, state, status, code) in [
            (false, "K0007", 500, "internal_error"),
            (false, "K0004", 404, "not_found"),
            (false, "23505", 409, "position_taken"),
            (true, "K0002", 409, "idempotency_key_reused"),
            (true, "K0004", 500, "internal_error"),
            (true, "23505", 500, "internal_error"),
            (false, "K0002", 500, "internal_error"),
            (false, "K0001", 409, "replay"),
            (true, "K0001", 409, "replay"),
            (true, "22023", 400, "bad_request"),
            (true, "57014", 500, "internal_error"),
        ] {
            assert_json(failure(Some(state), app), status, json!({"code":code})).await;
        }
    }

    #[tokio::test]
    async fn put_routes_report_the_template_and_never_retry_an_uncertain_write() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid(IDS[0]).unwrap(),
            }))
            .layer(middleware::from_fn(crate::observe));
        let browser = web("movie", json!([]));
        let phone = mobile("movie", json!([]));
        for (path, template, valid, invalid) in [
            (WEB, WEB, &browser, &phone),
            (
                MOBILE,
                "/api/v1/watching/top-picks/{kind}",
                &phone,
                &browser,
            ),
        ] {
            for (method, body, marker, status) in [
                ("PUT", valid, false, 500),
                ("PUT", invalid, false, 400),
                ("PUT", valid, true, 400),
                ("POST", valid, false, 405),
            ] {
                let mut request = Request::builder().method(method).uri(path);
                if marker {
                    request = request.header("x-kamille-write", "unexecuted");
                }
                let reply = app
                    .clone()
                    .oneshot(request.body(Body::from(body.to_string())).unwrap())
                    .await
                    .unwrap();
                assert_eq!(reply.status(), status);
                assert_eq!(reply.headers()["x-kamille-route"], template);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
