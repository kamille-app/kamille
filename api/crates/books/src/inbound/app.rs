//! The routes of the app.
use axum::Router;
use kamille_platform::{contract::Repeat, database::Error, reply::ApiError};
use sqlx::PgPool;

mod connection;
mod shelf;
mod statistics;

type Params = Vec<(String, String)>;

pub fn app_routes() -> Router<PgPool> {
    Router::new()
        .merge(connection::routes())
        .merge(shelf::routes())
        .merge(statistics::routes())
}

/// A repeat is always safe: these routes only read.
fn failure(error: Error) -> ApiError {
    ApiError::mobile(error).repeat(Repeat::Safe)
}
