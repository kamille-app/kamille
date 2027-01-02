//! Shared by the dashboard, the daily email and the hourly job. No identifiers or place names
//! go upstream.
use crate::core::forecast::{Ask, Forecast, read};
use chrono::NaiveDateTime;
use kamille_platform::outside;
use std::time::Duration;

pub(crate) async fn fetch(ask: &Ask, now: NaiveDateTime) -> Option<Forecast> {
    let endpoint = if ask.archive {
        outside::service("https://archive-api.open-meteo.com/v1/archive")
    } else {
        outside::service("https://api.open-meteo.com/v1/forecast")
    };
    let client = reqwest::Client::builder()
        .user_agent("Kamille/1.0 (weather)")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .ok()?;
    let mut response = client
        .get(endpoint)
        .query(&[
            ("latitude", format!("{:.1}", f64::from(ask.spot.lat) / 10.)),
            ("longitude", format!("{:.1}", f64::from(ask.spot.lon) / 10.)),
            ("start_date", ask.start.to_string()),
            ("end_date", ask.end.to_string()),
            ("timezone", "auto".into()),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min,precipitation_sum".into(),
            ),
        ])
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > 131072 {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    read(&serde_json::from_slice(&body).ok()?, ask, now)
}
