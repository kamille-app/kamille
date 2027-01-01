//! The SQL functions of the jobs. Each names the link or the run that it is for, and
//! does nothing once that is no longer the current one.
use super::tokens::Ticket;
use crate::core::{
    spotify::{Error, Result},
    sync::Start,
};
use kamille_platform::database::{command, scalar};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::PgPool;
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

/// The next person who waits to be connected.
pub(crate) async fn claim_link(db: &PgPool) -> Result<Option<Ticket>> {
    let sql = "SELECT public.kamille_worker_spotify_claim_link()";
    typed(scalar(sql).fetch_one(db).await?)
}
/// Connect the person, or say why that did not work.
pub(crate) async fn finish_link(db: &PgPool, ticket: Uuid, answer: Value) -> Result<()> {
    command("SELECT public.kamille_worker_spotify_link($1,$2)")
        .bind(ticket)
        .bind(answer)
        .execute(db)
        .await?;
    Ok(())
}

/// Every account to sync.
pub(crate) async fn targets(db: &PgPool) -> Result<Vec<Uuid>> {
    let sql = "SELECT public.kamille_worker_spotify_targets()";
    Ok(scalar(sql).fetch_all(db).await?)
}
/// A sync that a person asked for. Both are missing when another run is not over yet or
/// Spotify said to wait.
#[derive(Deserialize)]
pub(crate) struct Requested {
    pub account: Option<Uuid>,
    pub grant: Option<Start>,
}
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
