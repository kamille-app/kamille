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
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;

use crate::{ApiError, User};
use kamille_platform::connections;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/books/connection", get(connection))
}

/// What this server is set up for. The public router adds it to the book routes.
#[derive(Clone, Deserialize)]
pub(crate) struct HardcoverContext {
    pub(crate) catalog: bool,
}

async fn connection(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(context): Extension<HardcoverContext>,
) -> Result<Response, ApiError> {
    let found = connections::connections(&pool, &user.id, &["hardcover"])
        .await
        .map_err(ApiError::mobile)?;
    let Some(hardcover) = found.first() else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let mut body = hardcover.full(Utc::now().naive_utc());
    // Only Strava has something to say there.
    body.as_object_mut().unwrap().remove("erasedOnDisconnect");
    body["canSearch"] = json!(hardcover.can_sync() || context.catalog);
    Ok(Json(body).into_response())
}
