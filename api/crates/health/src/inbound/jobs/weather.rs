//! Gets the readings of yesterday and the forecast, for each place where somebody lives.
use crate::{
    core::forecast::Ask,
    outbound::{forecast, weather},
};
use chrono::{Days, Utc};
use kamille_platform::database::Error;
use serde_json::{Value, json};
use sqlx::PgPool;

pub async fn finalize_weather(db: &PgPool) -> Result<Value, Error> {
    let now = Utc::now().naive_utc();
    let homes = weather::homes(db).await?;
    let mut fetched = 0;
    let mut failed = 0;
    for home in homes.iter().filter(|home| home.due) {
        let ask = Ask {
            spot: home.spot,
            start: home.yesterday,
            end: home.yesterday + Days::new(7),
            archive: false,
        };
        if let Some(forecast) = forecast::fetch(&ask, now).await
            && weather::store_home(db, &forecast).await.is_ok()
        {
            fetched += 1;
        } else {
            failed += 1;
        }
    }
    if failed > 0 {
        tracing::warn!(failed, "weather refresh failed");
    }
    Ok(json!({"places":homes.len(),"fetched":fetched,"failed":failed}))
}
