//! Jobs about books, films and shows that a request leaves for the worker.
use crate::database::{self, scalar};
use serde_json::Value;
use sqlx::PgExecutor;
use uuid::Uuid;

/// The database did not take the job.
#[derive(Debug)]
pub struct Error(pub database::Error);

/// Leaves a job for the worker, in the transaction of a change if `db` is one. There is
/// no limit for the jobs that nobody waits for, and the ones queued here are such.
pub async fn queue(
    db: impl PgExecutor<'_>,
    user: &str,
    action: &str,
    payload: Value,
) -> Result<(), Error> {
    let _: bool = scalar("SELECT public.kamille_api_media_job($1,$2,$3,$4)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(action)
        .bind(payload)
        .fetch_one(db)
        .await
        .map_err(|e| Error(e.into()))?;
    Ok(())
}
