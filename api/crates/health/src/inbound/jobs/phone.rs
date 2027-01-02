//! Erases what the phone of somebody sent who disconnected it.
use crate::outbound::phone;
use kamille_platform::database::Error;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio::time::Instant;

/// A step at a time, for at most five seconds. The rest waits for the next run.
pub async fn erase_phones(db: &PgPool) -> Result<Value, Error> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut samples = 0_i64;
    let mut connections = 0_i64;
    let mut failed = false;
    let mut done = false;
    while !done && Instant::now() < deadline {
        match phone::erase(db).await? {
            Some(part) => {
                samples += i64::from(part.samples);
                connections += i64::from(part.connections);
                failed |= part.failed;
            }
            None => done = true,
        }
    }
    if failed {
        return Err(Error::Unusable);
    }
    Ok(json!({"samples":samples,"connections":connections,"done":done}))
}
