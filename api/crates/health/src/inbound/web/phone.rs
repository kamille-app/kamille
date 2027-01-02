//! Apple Health on the website, which shows only whether the phone sends something.
use crate::core::phone::iso;
use axum::{
    Extension, Json, Router, extract::State, http::StatusCode, response::Response, routing::get,
};
use chrono::{DateTime, Utc};
use kamille_platform::{
    database::{record, scalar},
    reply::{ApiError, web_json},
    request::Writer,
};
use kamille_shared::auth::User;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/integrations/apple-health", get(read).delete(unlink))
}

async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // The website never needs the mobile connection ID or the list of types.
    let row = record::<(Option<DateTime<Utc>>, i64)>(
        "SELECT last_batch_at, sample_count FROM public.kamille_api_apple_health WHERE user_id = $1",
    )
    .bind(&user.id)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load Apple Health"))?;
    let (last_batch, count) = row.unwrap_or_default();
    Ok(web_json(json!({
        "isConnected": row.is_some(),
        "lastBatchAt": last_batch.map(iso),
        "sampleCount": count,
    })))
}

fn unavailable() -> ApiError {
    ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Service temporarily unavailable",
    )
}

async fn unlink(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let response: Value = scalar("SELECT public.kamille_api_disconnect_health($1,$2)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .fetch_one(writer)
        .await
        .map_err(|e| ApiError::database(e, "Could not update integration"))?;
    if response["disconnected"] == false {
        return Err(ApiError::Web(StatusCode::NOT_FOUND, "Not connected"));
    }
    if response["disconnected"] != true {
        return Err(unavailable());
    }
    Ok(Json(json!({"disconnected":true})))
}
