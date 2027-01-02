//! The shelf of the app. Its changes are still in `api/server`.
use super::{Params, failure};
use crate::{
    core::shelf::{catalog_id, encode, page},
    outbound::shelf,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use kamille_platform::{
    reply::{ApiError, invalid, not_found},
    request::Writer,
};
use kamille_shared::auth::User;
use serde_json::json;
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/books", get(books))
        .route("/api/v1/books/{id}", get(book))
}

async fn book(
    Extension(Writer(writer)): Extension<Writer>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let missing = || not_found("Book not found.");
    let Some(id) = catalog_id(&raw) else {
        return Ok(missing());
    };
    let book = shelf::book(&pool, writer.as_ref(), &user.id, id).await;
    let Some(book) = book.map_err(failure)? else {
        return Ok(missing());
    };
    Ok(Json(book).into_response())
}

async fn books(
    Extension(Writer(writer)): Extension<Writer>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let page = match page(&params) {
        Ok(page) => page,
        Err(issues) => return Ok(invalid(issues)),
    };
    let found = shelf::page(&pool, writer.as_ref(), &user.id, page).await;
    let (items, next) = found.map_err(failure)?;
    let next_cursor = next.as_deref().map(encode);
    Ok(Json(json!({"items": items, "nextCursor": next_cursor})).into_response())
}
