//! Shared by the dashboard and the hourly finalizer. No identifiers or place names go upstream.
use chrono::{Datelike, NaiveDate, NaiveDateTime};
use kamille_platform::outside;
use serde_json::{Value, json};
use std::time::Duration;
pub async fn forecast(
    lat: i32,
    lon: i32,
    start: NaiveDate,
    end: NaiveDate,
    archive: bool,
    now: NaiveDateTime,
) -> Option<Value> {
    let endpoint = if archive {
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
    let mut res = client
        .get(endpoint)
        .query(&[
            ("latitude", format!("{:.1}", lat as f64 / 10.)),
            ("longitude", format!("{:.1}", lon as f64 / 10.)),
            ("start_date", start.to_string()),
            ("end_date", end.to_string()),
            ("timezone", "auto".into()),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min,precipitation_sum".into(),
            ),
        ])
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if body.len() + chunk.len() > 131072 {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    let result = serde_json::from_slice::<Value>(&body).ok()?;
    decode(&result, lat, lon, start, end, now)
}
fn decode(
    result: &Value,
    lat: i32,
    lon: i32,
    start: NaiveDate,
    end: NaiveDate,
    now: NaiveDateTime,
) -> Option<Value> {
    let daily = &result["daily"];
    let mut days = Vec::new();
    for (i, value) in daily["time"].as_array()?.iter().take(42).enumerate() {
        let raw = value.as_str()?;
        let day = raw.parse::<NaiveDate>().ok()?;
        if day.year() < 100 || raw != day.to_string() {
            return None;
        }
        if day < start || day > end {
            continue;
        }
        let num = |k: &str| daily[k][i].as_f64();
        days.push(json!({"day":day,"high":num("temperature_2m_max"),"low":num("temperature_2m_min"),"mm":num("precipitation_sum"),"code":num("weather_code").map(|n|n.round() as i32)}));
    }
    if days.is_empty() {
        return None;
    }
    Some(
        json!({"start":start,"end":end,"lat":lat,"lon":lon,"at":now,"offset":result["utc_offset_seconds"].as_i64().unwrap_or(0),"days":days}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_requested_days_and_nullable_readings() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let now = day.and_hms_opt(7, 0, 0).unwrap();
        let body = json!({"utc_offset_seconds": -28800, "daily": {
            "time":["2026-12-27","2026-12-28","2026-12-29"],
            "weather_code":[55,3,60],"temperature_2m_max":[-4,0,2]
        }});
        let data = decode(&body, -55, 30, day, day, now).unwrap();
        assert_eq!(data["offset"], -28800);
        assert_eq!(
            data["days"],
            json!([{"day":"2026-12-28","code":3,"high":0.0,"low":null,"mm":null}])
        );
        assert!(decode(&json!({}), -55, 30, day, day, now).is_none());
    }
}
