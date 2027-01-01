//! What calls this crate. The server already mounts both routers.
use axum::Router;
use sqlx::PgPool;

pub fn web_routes() -> Router<PgPool> {
    Router::new()
}

pub fn app_routes() -> Router<PgPool> {
    Router::new()
}
