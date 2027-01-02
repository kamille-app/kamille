//! The routes of the website.
use axum::Router;
use sqlx::PgPool;

pub(super) mod shelf;

pub use shelf::entry;

pub fn web_routes() -> Router<PgPool> {
    shelf::routes()
}
