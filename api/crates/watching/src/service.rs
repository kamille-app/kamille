//! What the server asks of this crate besides its routes.
use crate::{
    core::statistics::Totals,
    outbound::{diary, sharing, statistics},
};
use kamille_platform::database::Error;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// Who sees a new title on the shelf, and how many titles each may see.
pub async fn sharing_of(pool: &PgPool, user: &str) -> Result<Value, Error> {
    sharing::sharing(pool, user).await
}

/// What an account watched in a year, and its shelf as it is now.
pub async fn year_totals(pool: &PgPool, user: &str, year: i32) -> Result<Totals, Error> {
    statistics::year_totals(pool, user, year).await
}

/// One entry of the diary as the app shows it. Nothing if the account has no such entry.
pub async fn diary_entry(pool: &PgPool, user: &str, id: Uuid) -> Result<Option<Value>, Error> {
    let log = diary::entry(pool, user, id).await?;
    Ok(log.map(|log| log.present()))
}
