//! Imports of books and films that stopped, or that nobody confirmed. It happens in the night of
//! the catalogue, before the old titles go: a title that only such an import had goes with it.
use kamille_platform::database::scalar;
use serde_json::Value;
use sqlx::PgPool;

/// Ends them, and says which phones hear of it.
pub(super) async fn run(db: &PgPool, send: bool) -> Result<Vec<Value>, ()> {
    scalar("SELECT * FROM public.kamille_worker_expired_imports($1)")
        .bind(send)
        .fetch_all(db)
        .await
        .map_err(|_| ())
}
