//! The shelf of the website, for its owner only. Its changes are still in `api/server`.
use super::failure;
use crate::{
    core::entries::{Entry, is_status},
    outbound::entries,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use kamille_platform::reply::ApiError;
use kamille_shared::{auth::User, ids::parse_uuid};
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/reading/entries", get(list))
        .route("/api/reading/entries/{id}", get(entry))
}

#[derive(Serialize)]
struct Shelf {
    entries: Vec<Entry>,
}
#[derive(Serialize)]
struct Detail {
    entry: Entry,
}

async fn list(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let status = params
        .iter()
        .find(|(k, _)| k == "status")
        .map(|(_, v)| v.as_str())
        .filter(|status| !status.is_empty());
    if status.is_some_and(|status| !is_status(status)) {
        // Preserve the ArkType field error without echoing untrusted text.
        let message = r#"must be "currently_reading", "did_not_finish", "ignored", "paused", "read" or "want_to_read""#;
        let body = json!({
            "error": "Invalid request payload",
            "details": { "formErrors": [], "fieldErrors": { "status": [message] } }
        });
        return Ok((StatusCode::BAD_REQUEST, Json(body)).into_response());
    }
    let entries = entries::entries(&pool, &user.id, status, None)
        .await
        .map_err(|e| failure(e, "Failed to list books"))?;
    Ok(Json(Shelf { entries }).into_response())
}

async fn entry(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Json<Detail>, ApiError> {
    let missing = || ApiError::not_found("Book not found");
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    let entry = entries::entries(&pool, &user.id, None, Some(id))
        .await
        .map_err(|e| failure(e, "Failed to load book"))?
        .pop()
        .ok_or_else(missing)?;
    Ok(Json(Detail { entry }))
}
