//! A refresh can spend the refresh token it sends, so requests and sync jobs
//! take turns per account. Waiting for a turn holds no database connection.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::Duration,
};
use tokio::sync::{Mutex as Gate, OwnedMutexGuard};

/// How long another process gets to store the token it received before a
/// refusal of the previous one counts.
pub const SETTLE: Duration = Duration::from_millis(500);

/// The stored token this process claimed in the database, and until when.
#[derive(Default)]
pub struct Claim {
    pub version: String,
    pub until: i64,
}

pub async fn turn(user: &str) -> OwnedMutexGuard<Claim> {
    static GATES: OnceLock<Mutex<HashMap<String, Arc<Gate<Claim>>>>> = OnceLock::new();
    let gate = {
        let mut gates = GATES
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = chrono::Utc::now().timestamp();
        gates.retain(|_, gate| {
            Arc::strong_count(gate) > 1 || gate.try_lock().is_ok_and(|claim| claim.until > now)
        });
        gates.entry(user.to_owned()).or_default().clone()
    };
    gate.lock_owned().await
}
