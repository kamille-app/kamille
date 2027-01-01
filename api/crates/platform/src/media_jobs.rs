//! Jobs about books, films and shows that a worker does while a request waits.
use crate::database::{self, scalar};
use serde_json::Value;
use sqlx::{PgExecutor, PgPool};
use tokio::time::{Duration, Instant, sleep};
use uuid::Uuid;

/// Why a job has no answer.
#[derive(Debug)]
pub enum Error {
    /// The account has too many.
    Limited,
    /// It was not queued, or it can be asked for again.
    Database(database::Error),
    /// It was queued, but its answer cannot be read. A repeat would do it again.
    Unread(database::Error),
    /// What the worker said, for the website.
    Refused {
        status: u16,
        body: Value,
        retry_after: Option<u64>,
    },
    Unavailable,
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

/// Queues a job and waits for its answer.
pub async fn run(pool: &PgPool, user: &str, action: &str, payload: Value) -> Result<Value, Error> {
    let id = queue(pool, user, action, payload).await?;
    let deadline = Instant::now() + Duration::from_secs(33);
    let mut delay = 100;
    // No connection or transaction is held while the worker runs.
    while Instant::now() < deadline {
        sleep(Duration::from_millis(delay)).await;
        delay = (delay * 2).min(500);
        let reply: Option<Value> = scalar("SELECT public.kamille_api_media_result($1,$2)")
            .bind(user)
            .bind(id)
            .fetch_one(pool)
            .await
            // The job is queued, so a repeat would queue it again. With the switches
            // of compose.yaml nothing gets here. Without them another program has
            // to take the job: no worker in this repository does.
            .map_err(|e| Error::Unread(e.into()))?;
        if let Some(reply) = reply {
            return answer(reply);
        }
    }
    Err(Error::Unavailable)
}

/// The same for a job that only stores something in the catalogue. It can be asked for
/// again.
pub async fn fetch(
    pool: &PgPool,
    user: &str,
    action: &str,
    payload: Value,
) -> Result<Value, Error> {
    match run(pool, user, action, payload).await {
        Err(Error::Unread(error)) => Err(Error::Database(error)),
        answer => answer,
    }
}

fn answer(mut reply: Value) -> Result<Value, Error> {
    let status = reply["status"].as_u64().and_then(|n| u16::try_from(n).ok());
    let body = reply["body"].take();
    match status {
        Some(200) => Ok(body),
        Some(status @ 400..=599) => Err(Error::Refused {
            status,
            body,
            retry_after: reply["retryAfter"].as_u64(),
        }),
        _ => Err(Error::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_success_has_data() {
        let told = answer(json!({"status":200,"body":{"id":1}}));
        assert_eq!(told.unwrap(), json!({"id":1}));
        let told = answer(json!({"status":429,"body":{"error":"Later"},"retryAfter":7}));
        assert!(matches!(
            told,
            Err(Error::Refused { status: 429, retry_after: Some(7), body }) if body["error"] == "Later"
        ));
        for odd in [
            json!({}),
            json!({"status":204}),
            json!({"status":302}),
            json!({"status":70000}),
        ] {
            assert!(matches!(answer(odd), Err(Error::Unavailable)));
        }
    }
}
