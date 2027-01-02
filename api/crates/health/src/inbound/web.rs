//! The routes of the website.
use axum::Router;
use sqlx::PgPool;

mod phone;
mod weather;

pub fn web_routes() -> Router<PgPool> {
    Router::new()
        .merge(phone::routes())
        .merge(weather::routes())
}
