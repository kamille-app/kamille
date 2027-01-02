//! How Hardcover is doing, for the books of the app: a connection as on the page about
//! connections, and whether books can be searched.
use super::failure;
use crate::outbound::connection::hardcover;
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::Utc;
use kamille_platform::{contract::Contract, reply::ApiError, settings};
use kamille_shared::auth::User;
use serde_json::json;
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/books/connection", get(connection))
}

async fn connection(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let Some(hardcover) = hardcover(&pool, &user.id).await.map_err(failure)? else {
        return Ok(Contract::App.error(StatusCode::SERVICE_UNAVAILABLE));
    };
    let mut body = hardcover.full(Utc::now().naive_utc());
    // Only Strava has something to say there.
    body.as_object_mut().unwrap().remove("erasedOnDisconnect");
    body["canSearch"] = json!(hardcover.can_sync() || settings::hardcover_catalog().is_some());
    Ok(Json(body).into_response())
}
