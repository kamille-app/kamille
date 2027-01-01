//! The routes of the app.
use axum::Router;
use sqlx::PgPool;

mod weather;

pub fn app_routes() -> Router<PgPool> {
    Router::new().merge(weather::routes())
}
