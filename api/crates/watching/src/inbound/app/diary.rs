//! The diary of the app. Its changes are still in `api/server`.
use super::{Params, failure};
use crate::{
    core::diary::{encode, page},
    outbound::diary,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use kamille_platform::reply::{ApiError, invalid, not_found};
use kamille_shared::{auth::User, ids::parse_uuid};
use serde_json::json;
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/watching/diary", get(list))
        .route("/api/v1/watching/diary/{id}", get(entry))
}

async fn entry(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let missing = || not_found("Diary entry not found.");
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing());
    };
    let log = diary::entry(&pool, &user.id, id).await.map_err(failure)?;
    let Some(log) = log else {
        return Ok(missing());
    };
    Ok(Json(log.present()).into_response())
}

async fn list(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let page = match page(&params) {
        Ok(page) => page,
        Err(issues) => return Ok(invalid(issues)),
    };
    let mut logs = diary::page(&pool, &user.id, &page).await.map_err(failure)?;
    let next_cursor = (logs.len() > page.limit).then(|| encode(&logs[page.limit - 1].keys));
    logs.truncate(page.limit);
    let items: Vec<_> = logs.iter().map(|log| log.present()).collect();
    Ok(Json(json!({"items":items, "nextCursor":next_cursor})).into_response())
}
