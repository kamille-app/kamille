//! The web API owns authentication, validation and all shelf writes. Remote
//! catalogue requests and import processing are typed jobs for the worker.
//! What these features share is in `kamille_platform::media_changes`.
use axum::Router;
use sqlx::PgPool;

// books
pub(super) mod books;

// watching
mod screen_reads;
pub(super) mod screens;
mod watch;

// imports
pub(super) mod imports;
pub(super) mod preview;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(imports::routes())
        .merge(books::routes())
        .merge(watch::routes())
}
