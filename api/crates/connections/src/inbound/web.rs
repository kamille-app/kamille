//! The routes of the website.
use super::history;
use axum::{Router, routing::get};
use sqlx::PgPool;

pub fn web_routes() -> Router<PgPool> {
    Router::new().route(
        "/api/integrations/sync-history",
        get(history::history::<false>),
    )
}
