//! Web bulk undo for nutrition entries. The operation claim and all soft
//! deletes commit together, only after validating the affected row count.
use axum::{Extension, Json, body::Bytes, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::{BUSY, PREPARE, state},
    parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Data,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    ids: Vec<String>,
}

fn command(body: &[u8]) -> Option<Vec<Uuid>> {
    // Serde also accepts positional structs. Require named fields at both
    // levels, then decode the original bytes to catch repeated keys.
    let raw: Value = serde_json::from_slice(body).ok()?;
    let ids = raw.get("data")?.get("ids")?.as_array()?;
    if !(1..=100).contains(&ids.len()) {
        return None;
    }
    let Envelope { data } = serde_json::from_slice(body).ok()?;
    let mut ids = data
        .ids
        .iter()
        .map(|id| parse_uuid(id))
        .collect::<Option<Vec<_>>>()?;
    ids.sort_unstable();
    ids.dedup();
    Some(ids)
}

type Failure = (StatusCode, Json<Value>);

fn failure(state: Option<&str>) -> Failure {
    let (status, code) = match state {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private nutrition entry removal failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code})))
}

fn checked_reply(value: Value, distinct: usize) -> Option<Json<Value>> {
    let removed = value.get("removed")?.as_u64()?;
    (value.as_object()?.len() == 1 && removed <= distinct as u64).then_some(Json(value))
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Result<Json<Value>, Failure> {
    let ids = command(&body).ok_or_else(|| failure(Some("22023")))?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| failure(state(&e).as_deref()))?;
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_remove_entries($1, $2, $3)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(&ids)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;

    let reply = match result {
        Ok(value) => checked_reply(value, ids.len()),
        Err(error) => {
            let state = state(&error);
            tx.rollback().await.map_err(|_| failure(None))?;
            return Err(failure(state.as_deref()));
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return Err(failure(None));
    };
    tx.commit()
        .await
        .map_err(|e| failure(state(&e).as_deref()))?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
        response::IntoResponse,
    };
    use tower::ServiceExt;

    const FIRST: &str = "2d107f53-a1a7-469e-915c-71cb143bb53a";
    const SECOND: &str = "aa668e3d-36a1-54a4-aeec-75e72eb4d330";
    const PATH: &str = "/api/nutrition/entries/remove";

    fn routes() -> axum::Router<PgPool> {
        use axum::{
            Router,
            extract::DefaultBodyLimit,
            routing::{delete, post},
        };

        Router::new()
            .route(
                "/api/nutrition/entries/{id}",
                delete(crate::entry_mutations::write),
            )
            .route(
                "/api/nutrition/entries/{id}/restore",
                post(crate::entry_mutations::write),
            )
            .route(
                "/api/v1/nutrition/entries/{id}",
                delete(crate::entry_mutations::write),
            )
            .route(
                "/api/v1/nutrition/entries/{id}/restore",
                post(crate::entry_mutations::write),
            )
            .route("/api/nutrition/entries/remove", post(write))
            .layer(DefaultBodyLimit::max(8192))
    }

    fn parse(ids: Value) -> Option<Vec<Uuid>> {
        command(json!({"data":{"ids":ids}}).to_string().as_bytes())
    }

    #[test]
    fn bounds_the_original_list_before_normalizing_uuid_aliases() {
        let first = parse_uuid(FIRST).unwrap();
        let second = parse_uuid(SECOND).unwrap();
        assert_eq!(parse(json!([FIRST])), Some(vec![first]));
        assert_eq!(
            parse(json!([SECOND, FIRST.to_uppercase(), SECOND, FIRST])),
            Some(vec![first, second])
        );
        assert_eq!(parse(json!(vec![FIRST; 100])), Some(vec![first]));
        assert!(parse(json!(vec![FIRST; 101])).is_none());
        let ids: Vec<_> = (0..100)
            .map(|i| format!("7b99e94a-e9fd-4412-a882-{i:012x}"))
            .collect();
        assert_eq!(parse(json!(ids)).unwrap().len(), 100);
    }

    #[test]
    fn rejects_invalid_lists_and_individual_ids() {
        for ids in [
            Value::Null,
            json!([]),
            json!({}),
            json!(FIRST),
            json!([FIRST, null]),
            json!([FIRST, 1]),
            json!([[FIRST]]),
            json!([FIRST, "bad"]),
            json!([FIRST.replace('-', "")]),
            json!([format!(" {FIRST}")]),
            json!(["00000000-0000-9000-8000-000000000000"]),
            json!(["00000000-0000-4000-0000-000000000000"]),
        ] {
            assert!(parse(ids.clone()).is_none(), "{ids}");
        }
    }

    #[test]
    fn requires_exact_web_objects_including_unique_keys() {
        let data = json!({"ids":[FIRST]});
        for bad in [
            Value::Null,
            json!({}),
            json!([data]),
            json!({"data":null}),
            json!({"data":{}}),
            json!({"data":[[FIRST]]}),
            json!({"data":data,"userId":"other"}),
            json!({"data":data,"key":FIRST,"hash":"ab".repeat(32)}),
            json!({"data":data,"key":null}),
            json!({"data":data,"hash":null}),
            json!({"data":{"ids":[FIRST],"expectedVersion":1}}),
            json!({"data":{"ids":[FIRST],"extra":null}}),
        ] {
            assert!(command(bad.to_string().as_bytes()).is_none(), "{bad}");
        }
        for bad in [
            format!(r#"{{"data":{data},"data":{data}}}"#),
            format!(r#"{{"data":{{"ids":["{FIRST}"],"ids":["{SECOND}"]}}}}"#),
            format!(r#"{{"data":{{"\u0069ds":["{SECOND}"],"ids":["{FIRST}"]}}}}"#),
            format!(r#"{{"data":{data}}} null"#),
        ] {
            assert!(command(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[tokio::test]
    async fn accepts_only_exact_counts_up_to_the_distinct_id_count() {
        let ids = parse(json!([SECOND, FIRST, SECOND.to_uppercase()])).unwrap();
        for removed in 0..=2 {
            let value = json!({"removed":removed});
            let reply = checked_reply(value.clone(), ids.len())
                .unwrap()
                .into_response();
            assert_eq!(reply.status(), 200);
            assert!(!reply.headers().contains_key("x-kamille-write"));
            assert_eq!(
                to_bytes(reply.into_body(), 8192).await.unwrap(),
                value.to_string()
            );
        }
        for bad in [
            Value::Null,
            json!({}),
            json!([1]),
            json!({"removed":null}),
            json!({"removed":true}),
            json!({"removed":"1"}),
            json!({"removed":-1}),
            json!({"removed":1.0}),
            json!({"removed":1.5}),
            json!({"removed":3}),
            json!({"removed":1,"extra":null}),
            json!({"code":"unexecuted"}),
            json!({"status":200,"result":{"removed":1},"replayed":false}),
        ] {
            assert!(checked_reply(bad.clone(), ids.len()).is_none(), "{bad}");
        }
    }

    #[tokio::test]
    async fn errors_never_authorize_handoff() {
        for (state, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("22023"), 400, "bad_request"),
            (Some("K0004"), 500, "internal_error"),
            (Some("K0007"), 500, "internal_error"),
            (Some(BUSY), 503, BUSY),
            (None, 500, "internal_error"),
        ] {
            let reply = failure(state).into_response();
            assert_eq!(reply.status(), status);
            assert!(!reply.headers().contains_key("x-kamille-write"));
            assert_eq!(
                to_bytes(reply.into_body(), 8192).await.unwrap(),
                json!({"code":code}).to_string()
            );
        }
    }

    #[tokio::test]
    async fn only_bounded_web_posts_reach_the_pool_alongside_single_entry_routes() {
        // A closed lazy pool distinguishes valid dispatch from input rejection.
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(FIRST).unwrap(),
        }));
        let body = json!({"data":{"ids":[FIRST]}}).to_string();
        let room = 8192 - body.len();
        for (method, path, payload, status) in [
            (
                "POST",
                "/api/v1/nutrition/entries/remove",
                body.clone(),
                405,
            ),
            ("POST", "/api/nutrition/entries/remove/", body.clone(), 404),
            ("DELETE", PATH, body.clone(), 405),
            ("PATCH", PATH, body.clone(), 405),
            ("POST", PATH, r#"{"data":{"ids":[]}}"#.to_owned(), 400),
            ("POST", PATH, format!("{body}{}", " ".repeat(room + 1)), 413),
            ("POST", PATH, format!("{body}{}", " ".repeat(room)), 500),
            ("POST", PATH, body, 500),
        ] {
            let req = Request::builder()
                .method(method)
                .uri(path)
                .body(Body::from(payload))
                .unwrap();
            let reply = app.clone().oneshot(req).await.unwrap();
            assert_eq!(reply.status(), status, "{method} {path}");
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
    }
}
