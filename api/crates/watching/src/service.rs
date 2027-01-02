//! What the server asks of this crate besides its routes.
use crate::{
    core::statistics::{Totals, Watch},
    outbound::{diary, recent, sharing, statistics},
};
use chrono::{NaiveDate, Utc};
use kamille_platform::database::Error;
use serde_json::{Value, json};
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

/// The last films and the shows of now, for the home of the app if `mobile`, else for the
/// website's dashboard. `null` if the shelf is empty.
pub async fn recent(pool: &PgPool, user: &str, mobile: bool) -> Result<Value, Error> {
    let films = recent::films(pool, user).await?;
    let shows = recent::shows(pool, user, Utc::now().date_naive()).await?;
    if films.is_empty() && shows.is_empty() {
        return Ok(if recent::has_shelf(pool, user).await? {
            json!({"films": [], "shows": []})
        } else {
            Value::Null
        });
    }

    let posters = recent::posters(pool).await?;
    let films: Vec<_> = films
        .iter()
        .map(|film| film.present(posters.url(film.poster_path.as_deref()), mobile))
        .collect();
    let shows: Vec<_> = shows
        .iter()
        .map(|show| show.present(posters.url(show.poster_path.as_deref()), mobile))
        .collect();
    Ok(json!({"films": films, "shows": shows}))
}

/// Every film, log of a show and episode of these days, both included, in no order.
pub async fn watches(
    pool: &PgPool,
    user: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Watch>, Error> {
    statistics::each(pool, user, from, to).await
}
