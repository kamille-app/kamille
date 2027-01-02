//! The routes of the website.
use axum::Router;
use sqlx::PgPool;

mod phone;
mod private_log;
mod weather;
mod whoop;

pub fn web_routes() -> Router<PgPool> {
    Router::new()
        .merge(phone::routes())
        .merge(private_log::routes())
        .merge(weather::routes())
        .merge(whoop::routes())
}
