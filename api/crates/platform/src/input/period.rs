//! The period of a statistics route, or the answer that says what is wrong.
use crate::{
    reply::{ApiError, invalid},
    zones::account_day,
};
use axum::response::{IntoResponse, Response};
use chrono::{Datelike, NaiveDate};
use kamille_shared::stats_period::{Asked, Range, year};
use sqlx::PgPool;

async fn today(pool: &PgPool, user: &str) -> Result<NaiveDate, Response> {
    let day = account_day(pool, user).await;
    day.map_err(|e| ApiError::mobile(e).into_response())
}

pub async fn stats_range<'a>(
    pool: &PgPool,
    user: &str,
    params: &'a [(String, String)],
) -> Result<Range<'a>, Response> {
    let asked = Asked::parse(params).map_err(invalid)?;
    let end = match asked.to {
        Some(day) => day,
        None => today(pool, user).await?,
    };
    asked.until(end).map_err(invalid)
}

// Both v1 media stats routes use the same yearParam and accountToday.
pub async fn stats_year(
    pool: &PgPool,
    user: &str,
    params: &[(String, String)],
) -> Result<i32, Response> {
    match year(params).map_err(invalid)? {
        Some(year) => Ok(year),
        None => Ok(today(pool, user).await?.year()),
    }
}
