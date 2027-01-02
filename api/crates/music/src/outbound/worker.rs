//! The SQL functions of the jobs. Each names the link or the run that it is for, and
//! does nothing once that is no longer the current one.
use crate::core::{
    answers::{Requested, Start, Ticket, Tokens},
    spotify::{Error, Result},
};
use kamille_platform::{
    connections::waits_until,
    database::scalar,
    jobs::{
        ends::connect,
        tokens::{Ended, Saved},
    },
};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::time::Instant;
use uuid::Uuid;

impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}
fn typed<T: DeserializeOwned>(answer: Option<Value>) -> Result<Option<T>> {
    let typed = answer.map(serde_json::from_value).transpose();
    typed.map_err(|_| Error::Unavailable)
}

/// The next person who waits to be connected, and until when.
pub(crate) async fn claim_link(db: &PgPool) -> Result<Option<(Ticket, Instant)>> {
    let sql = "SELECT public.kamille_worker_spotify_claim_link()";
    let ticket: Option<Ticket> = typed(scalar(sql).fetch_one(db).await?)?;
    Ok(ticket.map(|ticket| {
        let until = waits_until(ticket.cipher.as_deref(), ticket.nonce.as_deref());
        (ticket, until)
    }))
}
/// Connect the person, or say why that did not work. This is the last step of the job, so there
/// is nothing else to do, whatever becomes of it.
pub(crate) async fn finish_link(db: &PgPool, ticket: Uuid, until: Instant, answer: &Value) {
    connect("Spotify", until, || {
        let save = scalar::<bool>("SELECT public.kamille_worker_spotify_link($1,$2)")
            .bind(ticket)
            .bind(answer)
            .fetch_one(db);
        // It answers `false` when the request is not open any more.
        async { save.await.map(|open| open.then_some(())) }
    })
    .await;
}

/// Every account to sync.
pub(crate) async fn targets(db: &PgPool) -> Result<Vec<Uuid>> {
    let sql = "SELECT public.kamille_worker_spotify_targets()";
    Ok(scalar(sql).fetch_all(db).await?)
}
/// The next sync that a person asked for.
pub(crate) async fn requested(db: &PgPool) -> Result<Option<Requested>> {
    let sql = "SELECT public.kamille_worker_spotify_request()";
    typed(scalar(sql).fetch_one(db).await?)
}
/// Begin a scheduled run. None when another one runs or Spotify said to wait.
pub(crate) async fn start(db: &PgPool, account: Uuid) -> Result<Option<Start>> {
    call(db, account, "start", json!({})).await
}
/// One step of a run. None when the run has ended or the person connected again.
pub(crate) async fn call<T: DeserializeOwned>(
    db: &PgPool,
    account: Uuid,
    action: &str,
    data: Value,
) -> Result<Option<T>> {
    let answer = scalar("SELECT public.kamille_worker_spotify($1,$2,$3)")
        .bind(account)
        .bind(action)
        .bind(data)
        .fetch_one(db)
        .await?;
    typed(answer)
}
/// One try to save renewed tokens. `old` and `new` are the `iv` of the two access tokens.
pub(crate) async fn renew(
    db: PgPool,
    account: Uuid,
    tokens: Value,
    old: String,
    new: String,
) -> Result<Saved> {
    let saved: Option<IgnoredAny> = call(&db, account, "renew", tokens.clone()).await?;
    if saved.is_some() {
        return Ok(Saved::Done);
    }
    let stored: Option<Tokens> = call(&db, account, "read", tokens).await?;
    let stored = stored.and_then(|stored| stored.iv);
    Ok(Saved::compare(stored.as_deref(), &old, &new))
}
/// The last step of a run: `finish`, or `error`. The database takes no tokens of the run
/// after it.
pub(crate) async fn end(
    db: &PgPool,
    account: Uuid,
    action: &str,
    mut report: Value,
    ended: Ended,
) -> Result<()> {
    report["run"] = json!(ended.run());
    let ended: Option<IgnoredAny> = call(db, account, action, report).await?;
    ended.map(|_| ()).ok_or(Error::Unavailable)
}
