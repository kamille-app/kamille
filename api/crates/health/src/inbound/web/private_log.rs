//! The button of the private log on the dashboard. The server mounts the GET of this address,
//! which is the week of several features.
use crate::outbound::private_log::{self, Pressed};
use axum::{
    Extension, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use kamille_platform::{
    contract::Repeat, database::Error, input::Input, reply::ApiError, request::Writer,
};
use kamille_shared::{auth::User, ids::parse_uuid};
use serde_json::Value;
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/training-week", post(press))
}

fn unavailable() -> ApiError {
    ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "Dashboard unavailable")
}
fn invalid() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}
/// One statement, and the ID from the page logs an entry only once.
fn failure(error: Error) -> ApiError {
    match error {
        Error::Unusable => unavailable(),
        error => ApiError::database(error, "Failed to save dashboard counter").repeat(Repeat::Safe),
    }
}

async fn press(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Result<Response, ApiError> {
    let data = input.fields;
    if data.len() != 2 {
        return Err(invalid());
    }
    let action = data
        .get("action")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "log" | "undo"))
        .ok_or_else(invalid)?;
    let id = data
        .get("requestId")
        .and_then(Value::as_str)
        .filter(|s| parse_uuid(s).is_some())
        .ok_or_else(invalid)?;
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let pressed = private_log::press(writer, &user.id, action, id).await;
    Ok(match pressed.map_err(failure)? {
        Pressed::Off => StatusCode::NOT_FOUND,
        Pressed::Changed => StatusCode::CONFLICT,
        Pressed::Done => StatusCode::NO_CONTENT,
    }
    .into_response())
}
