//! The routes of the website.
use super::history::{Found, page};
use crate::core::history::{Search, View};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use kamille_platform::reply::ApiError;
use kamille_shared::auth::User;
use sqlx::PgPool;

pub fn web_routes() -> Router<PgPool> {
    Router::new().route("/api/integrations/sync-history", get(syncs))
}

async fn syncs(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let wrong = |why| ApiError::Web(StatusCode::BAD_REQUEST, why);
    let search = Search::read(&params, View::Website);
    let search = search.ok_or(wrong("Invalid sync history query"))?;
    let found = page(&pool, &user.id, &search, View::Website).await;
    match found.map_err(|e| ApiError::database(e, "Couldn't load sync history"))? {
        Found::Page(page) => Ok(Json(page).into_response()),
        Found::Hidden => Err(wrong("Unknown service")),
        Found::Unknown => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}
