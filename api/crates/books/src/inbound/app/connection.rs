//! How Hardcover is doing, for the books of the app: a connection as on the page about
//! connections, and whether books can be searched.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::Utc;
use serde_json::json;
use sqlx::PgPool;

use kamille_platform::{connections, contract::Contract, reply::ApiError, settings};
use kamille_shared::auth::User;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/books/connection", get(connection))
}

async fn connection(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let found = connections::connections(&pool, &user.id, &["hardcover"])
        .await
        .map_err(ApiError::mobile)?;
    let Some(hardcover) = found.first() else {
        return Ok(Contract::App.error(StatusCode::SERVICE_UNAVAILABLE));
    };
    let mut body = hardcover.full(Utc::now().naive_utc());
    // Only Strava has something to say there.
    body.as_object_mut().unwrap().remove("erasedOnDisconnect");
    body["canSearch"] = json!(hardcover.can_sync() || settings::hardcover_catalog().is_some());
    Ok(Json(body).into_response())
}
