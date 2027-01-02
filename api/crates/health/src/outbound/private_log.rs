//! The private log in the database. Each function checks there, in the statement that reads or
//! changes something, that the log is switched on for the account. Nothing here or above it may
//! take the place of that check.
use chrono::NaiveDate;
use kamille_platform::database::{Error, scalar};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// What became of a press of the button on the dashboard.
pub(crate) enum Pressed {
    Done,
    /// The log is off for this account.
    Off,
    /// The entry to take back is not there, or was changed since.
    Changed,
}

/// The days of a week that have an entry, by their date. Nothing at all if the log is off.
pub(crate) async fn counts(
    writer: &PgPool,
    user: &str,
    start: NaiveDate,
    zone: &str,
) -> Result<Option<Value>, Error> {
    let counts = scalar("SELECT public.kamille_api_week_counters($1,$2,$3)");
    let counts = counts.bind(user).bind(start).bind(zone);
    Ok(counts.fetch_one(writer).await?)
}

/// Log an entry now, or take it back. `id` is from the page and makes it happen once.
pub(crate) async fn press(
    writer: &PgPool,
    user: &str,
    action: &str,
    id: &str,
) -> Result<Pressed, Error> {
    let reply = scalar::<Value>("SELECT public.kamille_api_write_dashboard_counter($1,$2,$3,$4)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(action)
        .bind(id)
        .fetch_one(writer)
        .await?;
    match reply["code"].as_str() {
        Some("not_found") => Ok(Pressed::Off),
        Some("conflict") => Ok(Pressed::Changed),
        _ if reply["success"] == true => Ok(Pressed::Done),
        _ => Err(Error::Unusable),
    }
}

/// What an assistant asks with its token, of which `hash` is the digest. The function checks
/// the token, its access and the switch once more.
pub(crate) async fn ask(
    writer: &PgPool,
    hash: &str,
    action: &str,
    sent: Value,
) -> Result<Value, Error> {
    let answer = scalar("SELECT public.kamille_api_connector_private_log($1,$2,$3)");
    let answer = answer.bind(hash).bind(action).bind(sent);
    Ok(answer.fetch_one(writer).await?)
}
