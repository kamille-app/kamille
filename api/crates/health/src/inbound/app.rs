//! The routes of the app.
use axum::Router;
use kamille_platform::{contract::Repeat, database::Error, reply::ApiError};
use sqlx::PgPool;

mod weather;

pub fn app_routes() -> Router<PgPool> {
    Router::new().merge(weather::routes())
}

/// A repeat is always safe: these routes read, or a change has a key.
fn failure(error: Error) -> ApiError {
    ApiError::mobile(error).repeat(Repeat::Safe)
}
