//! Todoist replaces the refresh token with every refresh. Sending one again gets
//! the same access token without a refresh token for a minute, and later revokes
//! the connection. So requests and sync jobs take turns per account, and
//! processes claim each refresh in the database. Neither holds a connection
//! while it waits.
use chrono::Utc;
use kamille_platform::database::PREPARE;
use serde_json::Value;
use sqlx::{PgExecutor, PgPool};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::Duration,
};
use tokio::sync::{Mutex as Gate, OwnedMutexGuard};
use uuid::Uuid;

/// How often to look for a token that someone else saves.
pub const POLL: Duration = Duration::from_millis(250);
/// How long another process gets to save its token before a refusal counts.
pub const SETTLE: Duration = Duration::from_millis(500);
/// How long it gets once Todoist showed that it did receive one.
pub const HANDOVER: Duration = Duration::from_secs(5);

/// The refresh token this process claimed in the database, and until when.
#[derive(Default)]
pub struct Claim {
    version: String,
    until: i64,
}

pub async fn turn(user: &str) -> OwnedMutexGuard<Claim> {
    static GATES: OnceLock<Mutex<HashMap<String, Arc<Gate<Claim>>>>> = OnceLock::new();
    let gate = {
        let mut gates = GATES
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = Utc::now().timestamp();
        gates.retain(|_, gate| {
            Arc::strong_count(gate) > 1 || gate.try_lock().is_ok_and(|claim| claim.until > now)
        });
        gates.entry(user.to_owned()).or_default().clone()
    };
    gate.lock_owned().await
}

pub async fn credential(
    db: impl PgExecutor<'_>,
    user: &str,
    operation: Uuid,
) -> sqlx::Result<Option<Value>> {
    sqlx::query_scalar("SELECT public.kamille_api_todoist_credential($1,$2)")
        .bind(user)
        .bind(operation)
        .persistent(*PREPARE)
        .fetch_one(db)
        .await
}

/// Claim one stored refresh token, named by its nonce, so that no other process
/// sends it too. The database accepts each claim once. A process claims two
/// slots of time, which outlast the request, and may try again while they last.
pub async fn claim(
    writer: &PgPool,
    user: &str,
    held: &mut Claim,
    id: Uuid,
    version: &str,
) -> sqlx::Result<bool> {
    const SLOT: i64 = 25;
    let slot = Utc::now().timestamp() / SLOT;
    let first = if held.version == version {
        slot.max(held.until / SLOT)
    } else {
        slot
    };
    let mut tx = writer.begin().await?;
    for n in first..slot + 2 {
        let name = format!("todoist-refresh:{id}:{version}:{n}");
        let operation = Uuid::new_v5(&Uuid::NAMESPACE_OID, name.as_bytes());
        match credential(&mut *tx, user, operation).await {
            Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("K0001") => {
                return Ok(false);
            }
            result => result?,
        };
    }
    tx.commit().await?;
    *held = Claim {
        version: version.to_owned(),
        until: (slot + 2) * SLOT,
    };
    Ok(true)
}

static WRITER: OnceLock<PgPool> = OnceLock::new();

/// Let the sync jobs of this process make claims. Their own login cannot.
pub fn claim_through(writer: PgPool) {
    let _ = WRITER.set(writer);
}
pub(crate) fn writer() -> Option<PgPool> {
    WRITER.get().cloned()
}
