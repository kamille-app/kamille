//! What the server asks of this crate besides its routes and jobs.
use crate::{
    core::{
        forecast::{Ask, Reading},
        weather::{Place, Spot},
    },
    outbound::{forecast, weather},
};
use chrono::{NaiveDate, Utc};
use kamille_platform::database::Error;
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
