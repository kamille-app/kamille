//! Apple Health on the website, which shows only whether the phone sends something.
use crate::{core::phone::web_status, outbound::phone};
use axum::{
    Extension, Json, Router, extract::State, http::StatusCode, response::Response, routing::get,
};
use kamille_platform::{
    contract::Repeat,
    database::Error,
    reply::{ApiError, web_json},
    request::Writer,
};
use kamille_shared::auth::User;
use serde_json::{Value, json};
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/integrations/apple-health", get(read).delete(unlink))
}

/// A repeat is always safe: one route reads, and the other disconnects what is connected.
fn failure(error: Error, message: &'static str) -> ApiError {
    ApiError::database(error, message).repeat(Repeat::Safe)
}
fn unavailable() -> ApiError {
    ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Service temporarily unavailable",
    )
}

async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let phone = phone::summary(&pool, &user.id).await;
    let phone = phone.map_err(|error| failure(error, "Failed to load Apple Health"))?;
    Ok(web_json(web_status(phone)))
}

async fn unlink(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let gone = phone::disconnect(writer, &user.id).await;
    gone.map_err(|error| failure(error, "Could not update integration"))?;
    Ok(Json(json!({"disconnected":true})))
}
