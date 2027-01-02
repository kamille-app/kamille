//! What the server asks of this crate besides its routes and jobs.
use crate::{
    core::{
        forecast::{Ask, Reading},
        weather::{Place, Spot},
        whoop::Recovery,
    },
    outbound::{forecast, private_log, weather, whoop},
};
use chrono::{Days, NaiveDate, Utc};
use kamille_platform::database::Error;
use serde_json::Value;
use sqlx::PgPool;
use std::collections::HashMap;

/// The place that an account chose for its weather.
pub async fn weather_place(pool: &PgPool, user: &str) -> Result<Option<Place>, Error> {
    weather::place(pool, user).await
}

/// The forecast for one day, straight from Open-Meteo. The place is in tenths of a degree.
pub async fn forecast_for(lat: i32, lon: i32, day: NaiveDate) -> Option<Reading> {
    let ask = Ask {
        spot: Spot { lat, lon },
        start: day,
        end: day,
        archive: false,
    };
    let forecast = forecast::fetch(&ask, Utc::now().naive_utc()).await?;
    forecast.days.into_iter().next()
}

/// How many entries of the private log each day of a week has, by its date. Nothing at all if
/// the log is off for this account.
pub async fn private_counts(
    writer: &PgPool,
    user: &str,
    start: NaiveDate,
    zone: &str,
) -> Result<Option<Value>, Error> {
    private_log::counts(writer, user, start, zone).await
}

/// A tool of an assistant for the private log. `hash` is the digest of its token, and the
/// account is the one of the token.
pub async fn ask_private_log(
    writer: &PgPool,
    hash: &str,
    action: &str,
    sent: Value,
) -> Result<Value, Error> {
    private_log::ask(writer, hash, action, sent).await
}

/// The tools of an assistant for the WHOOP days. `hash` is the digest of its token, and the
/// account is the one of the token.
pub async fn ask_whoop(writer: &PgPool, hash: &str, sent: &Value) -> Result<Value, Error> {
    whoop::ask(writer, hash, sent).await
}

/// What a week shows of its WHOOP days, by their date: the recovery in percent, and the form
/// for the app or the website.
pub async fn whoop_week(
    pool: &PgPool,
    user: &str,
    start: NaiveDate,
    app: bool,
) -> Result<HashMap<NaiveDate, (Option<i32>, Value)>, Error> {
    let end = start.checked_add_days(Days::new(7));
    let days = whoop::days(pool, user, Some(start), end, 7).await?;
    let week = days
        .iter()
        .map(|day| (day.local_date, (day.recovery_score, day.signal(app))));
    Ok(week.collect())
}

/// What the charts need of every cycle in these days, both included.
pub async fn whoop_recoveries(
    pool: &PgPool,
    user: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Recovery>, Error> {
    whoop::recoveries(pool, user, from, to).await
}

/// The recovery and the strain to show beside a workout of each of these days. A day without
/// both is not in it.
pub async fn whoop_badges(
    pool: &PgPool,
    user: &str,
    days: &[NaiveDate],
) -> Result<HashMap<NaiveDate, Value>, Error> {
    whoop::badges(pool, user, days).await
}
