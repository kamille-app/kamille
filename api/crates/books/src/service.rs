//! What the server asks of this crate besides its routes.
use crate::outbound::{entries, shelf, statistics};
use kamille_platform::database::Error;
use kamille_shared::stats_period::Range;
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub use crate::core::statistics::{Begun, Finish};

/// A book on the shelf as the app shows it, by its number at Hardcover. Nothing if the account
/// does not have it. The writer signs the address of its cover.
pub async fn shelf_book(
    pool: &PgPool,
    writer: &PgPool,
    user: &str,
    id: i32,
) -> Result<Option<Value>, Error> {
    shelf::book(pool, Some(writer), user, id).await
}

/// An entry of the shelf as the website shows it. Nothing if the account does not have it.
pub async fn shelf_entry(
    pool: &PgPool,
    user: &str,
    id: Uuid,
) -> Result<Option<impl Serialize + use<>>, Error> {
    Ok(entries::entries(pool, user, None, Some(id)).await?.pop())
}

/// What an account read in a period: how many books it began, and each one that it finished.
pub async fn reading_of(
    pool: &PgPool,
    user: &str,
    range: &Range<'_>,
) -> Result<(Begun, Vec<Finish>), Error> {
    let begun = statistics::begun(pool, user, range).await?;
    Ok((begun, statistics::finishes(pool, user, range).await?))
}
