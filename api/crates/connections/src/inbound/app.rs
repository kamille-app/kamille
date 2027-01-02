//! The routes of the app. The pages for books and fitness have addresses of their own.
use super::history::page;
use crate::core::history::{Search, View, wrong_field};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use kamille_platform::{
    contract::Repeat,
    input::{AppInput, invalid},
    reply::{ApiError, not_found},
};
use kamille_shared::auth::User;
use sqlx::PgPool;

type Params = Vec<(String, String)>;

pub fn app_routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/connections/syncs", get(all))
        .route("/api/v1/books/syncs", get(books))
        .route("/api/v1/fitness/connections/{service}/syncs", get(fitness))
}

async fn all(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
    _: AppInput<false, false>,
) -> Result<Response, ApiError> {
    const WRONG: &str = "Invalid sync history query";
    if let Some(field) = wrong_field(&params) {
        return Ok(invalid(true, field, WRONG));
    }
    let search = Search::read(&params, View::App);
    let search = search.ok_or(ApiError::Web(StatusCode::BAD_REQUEST, WRONG))?;
    let page = page(&pool, &user.id, &search, View::App).await;
    Ok(Json(page.map_err(ApiError::mobile)?).into_response())
}

/// Only this one says that a repeat is safe while the database is busy.
async fn books(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let page = one_service(&pool, &user.id, params, "hardcover").await;
    page.map_err(|e| e.repeat(Repeat::Safe))
}

async fn fitness(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(service): Path<String>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    if !matches!(service.as_str(), "hevy" | "strava" | "whoop") {
        return Ok(not_found("There is no such connection."));
    }
    one_service(&pool, &user.id, params, &service).await
}

/// The service of the address counts, whatever the query says.
async fn one_service(
    pool: &PgPool,
    user: &str,
    mut params: Params,
    service: &str,
) -> Result<Response, ApiError> {
    params.retain(|(key, _)| key != "service");
    params.push(("service".into(), service.into()));
    if let Some(field) = wrong_field(&params) {
        let why = match field {
            "limit" => "limit must be from 1 to 100",
            "cursor" => "cursor must be a nextCursor from this list",
            _ => "include must be changes or all",
        };
        return Ok(invalid(true, field, why));
    }
    let search = Search::read(&params, View::OneService).ok_or(ApiError::Mobile)?;
    let page = page(pool, user, &search, View::OneService).await;
    Ok(Json(page.map_err(ApiError::mobile)?).into_response())
}
