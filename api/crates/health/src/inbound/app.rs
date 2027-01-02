//! The routes of the app.
use axum::Router;
use sqlx::PgPool;

mod phone;
mod weather;

pub fn app_routes() -> Router<PgPool> {
    Router::new()
        .merge(phone::routes())
        .merge(weather::routes())
}
