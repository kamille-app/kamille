//! What the server asks of this crate besides its routes and jobs.
use crate::{
    core::{
        forecast::{Ask, Reading},
        weather::{Place, Spot},
    },
    outbound::{forecast, private_log, weather, whoop},
};
use chrono::{NaiveDate, Utc};
use kamille_platform::database::Error;
use serde_json::Value;
use sqlx::PgPool;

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
