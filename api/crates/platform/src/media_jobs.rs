//! Jobs about books, films and shows that a request leaves for the worker.
use crate::database::{self, scalar};
use serde_json::Value;
use sqlx::PgExecutor;
use uuid::Uuid;

/// Why a job was not queued.
#[derive(Debug)]
pub enum Error {
    /// The account has too many.
    Limited,
    Database(database::Error),
}

/// Leaves a job for the worker, in the transaction of a change if `db` is one.
pub async fn queue(
    db: impl PgExecutor<'_>,
    user: &str,
    action: &str,
    payload: Value,
) -> Result<Uuid, Error> {
    let id = Uuid::new_v4();
    let queued: bool = scalar("SELECT public.kamille_api_media_job($1,$2,$3,$4)")
        .bind(user)
        .bind(id)
        .bind(action)
        .bind(payload)
        .fetch_one(db)
        .await
        .map_err(|e| Error::Database(e.into()))?;
    if queued { Ok(id) } else { Err(Error::Limited) }
}
