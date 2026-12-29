//! Bun authenticates the public request, normalizes the selector and queues
//! the badge after success. The database function claims the operation ID
//! and applies the change in one statement, including across replicas.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{StatusCode, Uri},
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::write_auth::VerifiedWrite;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/notifications/read", post(mark_read))
        .route("/api/v1/notifications/read", post(mark_read))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Selector {
    All(bool),
    Ids(Vec<String>),
}

fn selector(body: &[u8]) -> Option<(bool, Vec<Uuid>)> {
    match serde_json::from_slice(body).ok()? {
        Selector::All(true) => Some((true, Vec::new())),
        Selector::Ids(ids) if (1..=100).contains(&ids.len()) => {
            let ids = ids
                .iter()
                .map(|id| crate::parse_uuid(id))
                .collect::<Option<_>>()?;
            Some((false, ids))
        }
        _ => None,
    }
}

async fn mark_read(
    State(pool): State<PgPool>,
    Extension(write): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Result<Json<Value>, StatusCode> {
    let (all, ids) = selector(&body).ok_or(StatusCode::BAD_REQUEST)?;
    let result = sqlx::query_scalar::<_, Option<i32>>(
        "SELECT public.kamille_api_mark_notifications_read($1, $2, $3, $4, $5)",
    )
    .bind(write.user_id)
    .bind(write.operation_id)
    .bind(uri.path().starts_with("/api/v1/"))
    .bind(all)
    .bind(ids)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await;
    response(result)
}

fn response(result: Result<Option<i32>, sqlx::Error>) -> Result<Json<Value>, StatusCode> {
    // Neither a replay nor an uncertain outcome permits a second write in Bun.
    match result {
        Ok(Some(count)) => Ok(Json(json!({ "unreadCount": count }))),
        Ok(None) => Err(StatusCode::CONFLICT),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if code.as_deref() == Some("22023") {
                return Err(StatusCode::BAD_REQUEST);
            }
            tracing::error!(
                sql_state = code.as_deref().unwrap_or("unavailable"),
                "notification write failed"
            );
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-4412-A882-9719E66841CE";

    #[test]
    fn normalized_selectors_preserve_uuid_and_count_boundaries() {
        assert_eq!(selector(br#"{"all":true}"#), Some((true, vec![])));
        let id = Uuid::parse_str(ID).unwrap();
        for n in [1, 100] {
            let body = json!({"ids": vec![ID; n]}).to_string();
            assert_eq!(selector(body.as_bytes()), Some((false, vec![id; n])));
        }
    }

    #[tokio::test]
    async fn invalid_selectors_are_rejected_on_both_routes() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "test-user".into(),
            operation_id: Uuid::parse_str(ID).unwrap(),
        }));
        for path in ["/api/notifications/read", "/api/v1/notifications/read"] {
            for body in [
                json!({}),
                json!({"all": false}),
                json!({"all": true, "ids": [ID]}),
                json!({"all": true, "userId": "other"}),
                json!({"ids": []}),
                json!({"ids": [ID, "bad"]}),
                json!({"ids": vec![ID; 101]}),
            ] {
                let request = Request::post(path)
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status(), StatusCode::BAD_REQUEST);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }

    #[test]
    fn only_a_confirmed_change_returns_a_badge_count() {
        for count in [0, 42] {
            assert_eq!(
                response(Ok(Some(count))).unwrap().0,
                json!({"unreadCount": count})
            );
        }
        assert_eq!(response(Ok(None)).unwrap_err(), StatusCode::CONFLICT);
        assert_eq!(
            response(Err(sqlx::Error::PoolTimedOut)).unwrap_err(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }
}
