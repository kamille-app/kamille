//! The routes of the website.
use axum::Router;
use sqlx::PgPool;

mod weather;

pub fn web_routes() -> Router<PgPool> {
    Router::new().merge(weather::routes())
}
