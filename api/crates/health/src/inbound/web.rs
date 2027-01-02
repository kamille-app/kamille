//! The routes of the website.
use axum::Router;
use sqlx::PgPool;

mod phone;
mod private_log;
mod weather;

pub fn web_routes() -> Router<PgPool> {
    Router::new()
        .merge(phone::routes())
        .merge(private_log::routes())
        .merge(weather::routes())
}
