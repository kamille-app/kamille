//! The routes of the website.
use axum::Router;
use kamille_platform::{contract::Repeat, database::Error, reply::ApiError};
use sqlx::PgPool;

mod weather;

pub fn web_routes() -> Router<PgPool> {
    Router::new().merge(weather::routes())
}

/// A repeat is always safe: these routes read, or set the same again.
fn failure(error: Error, message: &'static str) -> ApiError {
    ApiError::database(error, message).repeat(Repeat::Safe)
}
