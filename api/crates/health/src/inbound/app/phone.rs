//! Apple Health in the app. All writes are keyless in v1, including the batches.
use crate::core::phone::{iso, prepare};
use axum::{
    Extension, Json, Router,
    extract::State,
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use kamille_platform::{
    contract::Contract,
    database::{record, scalar},
    input::{AppInput, invalid},
    reply::ApiError,
    request::Writer,
};
use kamille_shared::auth::User;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/apple-health", get(read).put(change).delete(change))
        .route("/api/v1/apple-health/batches", post(batch))
}

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

#[derive(sqlx::FromRow)]
struct AppleHealth {
    public_id: Uuid,
    connected_at: DateTime<Utc>,
    last_batch_at: Option<DateTime<Utc>>,
    sample_count: i64,
    stored_bytes: i64,
    types: Value,
}

// APPLE_HEALTH_LIMITS.bytesPerAccount in src/lib/limits.ts.
const MAX_STORED_BYTES: i64 = 2 * 1024 * 1024 * 1024;

async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let connection = record::<AppleHealth>(
        "SELECT public_id, connected_at, last_batch_at, sample_count, stored_bytes, types
           FROM public.kamille_api_apple_health WHERE user_id = $1",
    )
    .bind(&user.id)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let row = connection.as_ref();
    Ok(Json(json!({
        "isConnected": row.is_some(),
        "connectionId": row.map(|c| c.public_id),
        "connectedAt": row.map(|c| iso(c.connected_at)),
        "lastBatchAt": row.and_then(|c| c.last_batch_at).map(iso),
        "sampleCount": row.map_or(0, |c| c.sample_count),
        "storedBytes": row.map_or(0, |c| c.stored_bytes),
        "maxStoredBytes": MAX_STORED_BYTES,
        "types": connection.map_or_else(|| json!([]), |c| c.types),
    })))
}

async fn change(
    state: State<PgPool>,
    user: Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    input: AppInput<false, false>,
) -> Result<Response, ApiError> {
    let Some(writer) = writer else {
        return Ok(unavailable());
    };
    let connect = input.method == Method::PUT;
    let sql = if connect {
        "SELECT public.kamille_api_connect_health($1,$2)"
    } else {
        "SELECT public.kamille_api_disconnect_health($1,$2)"
    };
    let result: Value = scalar(sql)
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .fetch_one(&writer)
        .await
        .map_err(ApiError::mobile)?;
    if connect && result == json!({"connected": true}) {
        return Ok(read(state, user).await?.into_response());
    }
    if !connect && result == json!({"disconnected": true}) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Err(ApiError::Mobile)
}

async fn batch(
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    input: AppInput<false, true>,
) -> Response {
    let Some(writer) = writer else {
        return unavailable();
    };
    let batch = match prepare(&input.fields) {
        Ok(b) => b,
        Err((field, message)) => return invalid(true, field, message),
    };
    let result = scalar::<Value>("SELECT public.kamille_api_health_batch($1,$2,$3,$4)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(batch.connection)
        .bind(batch.data)
        .fetch_one(&writer)
        .await;
    let Ok(mut counts) = result else {
        return ApiError::Mobile.into_response();
    };
    if counts.get("code").is_some() {
        return (StatusCode::CONFLICT, Json(json!({"error":counts}))).into_response();
    }
    counts["rejected"] = batch.rejected.into();
    counts["trimmed"] = batch.trimmed.into();
    Json(counts).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        extract::Request,
    };
    use kamille_platform::request::AppSession;
    use tower::ServiceExt;

    #[tokio::test]
    async fn writes_need_no_key_and_only_batches_need_json() {
        // A closed pool catches accidental reads. Unavailable writes establish
        // that a request passed validation without providing a key.
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .layer(Extension(Writer(None)))
            .layer(Extension(User { id: "owner".into() }))
            .layer(Extension(AppSession::for_tests()))
            .with_state(pool);
        let empty = r#"{"connectionId":"f0671e9f-6817-4dad-b55d-58e36d63f059","samples":[],"deleted":[],"sources":[]}"#;
        for (method, path, body, status, code) in [
            ("PUT", "", "", 503, "unavailable"),
            ("DELETE", "", "", 503, "unavailable"),
            ("POST", "/batches", empty, 503, "unavailable"),
            ("POST", "/batches", "{", 422, "invalid_request"),
        ] {
            let mut request = Request::builder()
                .method(method)
                .uri(format!("/api/v1/apple-health{path}"));
            if !body.is_empty() {
                request = request.header("content-type", "application/json");
            }
            let request = request.body(Body::from(body)).unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();
            assert_eq!(reply.status(), status, "{method} {path} {body}");
            let body = to_bytes(reply.into_body(), 4096).await.unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["error"]["code"], code, "{method} {path}");
        }
    }
}
