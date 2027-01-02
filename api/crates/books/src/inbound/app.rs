//! The routes of the app.
use axum::{Router, routing::get};
use sqlx::PgPool;

mod connection;
mod shelf;
mod statistics;
mod totals;

pub use shelf::book;

pub fn app_routes() -> Router<PgPool> {
    Router::new()
        .merge(connection::routes())
        .merge(shelf::routes())
        .merge(totals::routes())
        .route("/api/v1/books/statistics", get(statistics::books))
}
