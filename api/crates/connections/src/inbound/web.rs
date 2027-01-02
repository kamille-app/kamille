//! The routes of the website.
use super::{
    connections::github_sharing,
    directory::{accounts, github_available, providers},
    history::page,
};
use crate::{
    core::history::{CALENDAR, Search, View},
    outbound::history,
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use kamille_platform::reply::ApiError;
use kamille_shared::auth::User;
use serde_json::Value;
use sqlx::PgPool;

pub fn web_routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/accounts", get(accounts))
        .route("/api/integrations/providers", get(providers))
        .route("/api/integrations/github/available", get(github_available))
        .route("/api/integrations/github/sharing", get(github_sharing))
        .route("/api/integrations/sync-history", get(syncs))
}

async fn syncs(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    let wrong = |why| ApiError::Web(StatusCode::BAD_REQUEST, why);
    let search = Search::read(&params, View::Website);
    let search = search.ok_or(wrong("Invalid sync history query"))?;
    let failed = |e| ApiError::database(e, "Couldn't load sync history");
    if search.provider == Some(CALENDAR) {
        let enabled = history::calendar_enabled(&pool, &user.id).await;
        if !enabled.map_err(failed)? {
            return Err(wrong("Unknown service"));
        }
    }
    let page = page(&pool, &user.id, &search, View::Website).await;
    page.map(Json).map_err(failed)
}
