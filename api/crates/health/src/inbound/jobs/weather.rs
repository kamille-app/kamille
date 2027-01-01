//! Gets the readings of yesterday and the forecast, for each place where somebody lives.
use crate::inbound::forecast::forecast;
use chrono::{Days, NaiveDate, Utc};
use kamille_platform::database::{Error, command, record};
use serde_json::{Value, json};
use sqlx::PgPool;

pub async fn finalize_weather(db: &PgPool) -> Result<Value, Error> {
    let now = Utc::now().naive_utc();
    let places = record::<(i32, i32, NaiveDate, bool)>(
        "SELECT lat,lon,yesterday,due FROM public.kamille_worker_weather_plan()",
    )
    .fetch_all(db)
    .await?;
    let mut fetched = 0;
    let mut failed = 0;
    for &(lat, lon, day, due) in &places {
        if !due {
            continue;
        }
        let forecast = forecast(lat, lon, day, day + Days::new(7), false, now).await;
        if let Some(data) = forecast
            && command("SELECT public.kamille_worker_weather_store($1)")
                .bind(data)
                .execute(db)
                .await
                .is_ok()
        {
            fetched += 1;
        } else {
            failed += 1;
        }
    }
    if failed > 0 {
        tracing::warn!(failed, "weather refresh failed");
    }
    Ok(json!({"places":places.len(),"fetched":fetched,"failed":failed}))
}
