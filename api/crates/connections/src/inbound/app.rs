//! The routes of the app. The pages for books and fitness have addresses of their own.
use super::history::{self, service_history};
use axum::{
    Extension, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::Response,
    routing::get,
};
use kamille_platform::{
    contract::{Contract, Repeat},
    input::{AppInput, invalid},
    reply::{ApiError, not_found},
};
use kamille_shared::auth::User;
use sqlx::PgPool;

type Params = Query<Vec<(String, String)>>;

pub fn app_routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/connections/syncs", get(all))
        .route("/api/v1/books/syncs", get(books))
        .route("/api/v1/fitness/connections/{service}/syncs", get(fitness))
}

async fn all(
    state: State<PgPool>,
    user: Extension<User>,
    query: Params,
    _: AppInput<false, false>,
) -> Result<Response, ApiError> {
    if let Some(field) = history::invalid_mobile_field(&query) {
        return Ok(invalid(true, field, "Invalid sync history query"));
    }
    let response = history::history::<true>(state, user, query).await?;
    Ok(if response.status() == StatusCode::NO_CONTENT {
        Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
    } else {
        response
    })
}

/// Only this one says that a repeat is safe while the database is busy.
async fn books(
    state: State<PgPool>,
    user: Extension<User>,
    query: Params,
) -> Result<Response, ApiError> {
    service_history(state, user, query, "hardcover")
        .await
        .map_err(|e| e.repeat(Repeat::Safe))
}

async fn fitness(
    state: State<PgPool>,
    user: Extension<User>,
    Path(service): Path<String>,
    query: Params,
) -> Result<Response, ApiError> {
    if !matches!(service.as_str(), "hevy" | "strava" | "whoop") {
        return Ok(not_found("There is no such connection."));
    }
    service_history(state, user, query, &service).await
}
