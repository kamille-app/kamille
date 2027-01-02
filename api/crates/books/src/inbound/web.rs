//! The routes of the website.
use axum::Router;
use kamille_platform::{contract::Repeat, database::Error, reply::ApiError};
use sqlx::PgPool;

mod shelf;

pub fn web_routes() -> Router<PgPool> {
    shelf::routes()
}

/// A repeat is always safe: these routes only read.
fn failure(error: Error, message: &'static str) -> ApiError {
    ApiError::database(error, message).repeat(Repeat::Safe)
}
