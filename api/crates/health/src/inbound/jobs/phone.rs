//! Erases what the phone of somebody sent who disconnected it.
use kamille_platform::database::{Error, record};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio::time::Instant;

/// Erase what disconnected phones have sent, a step at a time, for at most five seconds.
pub async fn erase_phones(db: &PgPool) -> Result<Value, Error> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut samples = 0_i64;
    let mut connections = 0_i64;
    let mut failed = false;
    loop {
        let done = if Instant::now() >= deadline {
            false
        } else if let Some((rows, erased, error)) = record::<(i32, i32, bool)>(
            "SELECT samples, connections, failed FROM public.kamille_worker_erase_health()",
        )
        .fetch_optional(db)
        .await?
        {
            samples += i64::from(rows);
            connections += i64::from(erased);
            failed |= error;
            continue;
        } else {
            true
        };
        return if failed {
            Err(Error::Unusable)
        } else {
            Ok(json!({"samples":samples,"connections":connections,"done":done}))
        };
    }
}
