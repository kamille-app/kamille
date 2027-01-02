//! The places and the weather in the database.
use crate::core::{
    forecast::{Forecast, Gap},
    weather::{Place, Spot},
};
use chrono::NaiveDate;
use kamille_platform::{
    database::{Error, command, record, scalar},
    preferences, zones,
};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

/// The key of a request of the app and the hash of what it sent.
pub(crate) type Receipt = (Uuid, String);

/// What became of a change with a key.
pub(crate) enum Change {
    Saved,
    /// The same request was saved before. Nothing changed now.
    Replayed,
    /// The key of the request belongs to another one.
    KeyReused,
}

pub(crate) async fn place(pool: &PgPool, user: &str) -> Result<Option<Place>, Error> {
    let place = record::<(String, NaiveDate)>(
        "SELECT name, effective_from FROM public.weather_locations
          WHERE user_id = $1 ORDER BY effective_from DESC LIMIT 1",
    );
    let place = place.bind(user).fetch_optional(pool).await?;
    Ok(place.map(|(name, since)| Place { name, since }))
}

/// The unit in which an account reads temperatures.
pub(crate) async fn unit(pool: &PgPool, user: &str) -> Result<&'static str, Error> {
    preferences::temperature_unit_of(pool, user).await
}

/// The name of the place now and the days of every place, from the same snapshot. SQL writes
/// the days, because PostgreSQL gives a `real` its short decimal form.
pub(crate) async fn days(
    pool: &PgPool,
    user: &str,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<(Option<String>, Value), Error> {
    let days = record(
        "SELECT (SELECT name FROM public.weather_locations
                  WHERE user_id = $1 ORDER BY effective_from DESC LIMIT 1),
                COALESCE((SELECT jsonb_agg(jsonb_build_object(
                  'date',date,'temperatureMaxC',temperature_max_c,'temperatureMinC',temperature_min_c,
                  'precipitationMm',precipitation_mm,'weatherCode',weather_code,
                  'kind',CASE WHEN final THEN 'observed' ELSE 'forecast' END) ORDER BY date)
                  FROM public.kamille_api_weather_range
                 WHERE user_id = $1 AND date BETWEEN $2 AND $3), '[]'::jsonb)",
    );
    Ok(days
        .bind(user)
        .bind(start)
        .bind(end)
        .fetch_one(pool)
        .await?)
}

/// The days between these whose readings are missing or old.
pub(crate) async fn gaps(
    writer: &PgPool,
    user: &str,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<Vec<Gap>, Error> {
    let gaps = scalar::<Json<Vec<(NaiveDate, i32, i32, bool)>>>(
        "SELECT public.kamille_api_direct_weather($1,NULL,'plan',$2)",
    );
    let gaps = gaps.bind(user).bind(json!({"start":start,"end":end}));
    let gaps = gaps.fetch_one(writer).await?.0.into_iter();
    Ok(gaps
        .map(|(date, lat, lon, absent)| Gap {
            date,
            spot: Spot { lat, lon },
            absent,
        })
        .collect())
}

/// Store an answer for an account that has the place.
pub(crate) async fn store(writer: &PgPool, user: &str, forecast: &Forecast) -> Result<(), Error> {
    command("SELECT public.kamille_api_direct_weather($1,$2,'store',$3)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(Json(forecast))
        .execute(writer)
        .await?;
    Ok(())
}

/// Save what the website sent, all of it or nothing. The place counts from the day that it
/// is in the requested zone, or else in that of the account.
pub(crate) async fn save(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    place: Option<(&str, Spot)>,
    zone: Option<&str>,
    unit: Option<&str>,
) -> Result<(), Error> {
    let mut tx = writer.begin().await?;
    if let Some((name, spot)) = place {
        let today = zones::day_in(reader, user, zone).await?;
        command("SELECT public.kamille_api_save_weather_place($1,$2,$3,$4,$5,$6,NULL,NULL)")
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(today)
            .bind(name)
            .bind(spot.lat)
            .bind(spot.lon)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(unit) = unit {
        command("SELECT public.kamille_api_direct_weather($1,$2,'unit',$3)")
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(json!({"unit":unit}))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Forget every place of an account.
pub(crate) async fn clear(writer: &PgPool, user: &str) -> Result<(), Error> {
    command("SELECT public.kamille_api_clear_weather($1,$2,NULL,NULL)")
        .bind(user)
        .bind(Uuid::new_v4())
        .execute(writer)
        .await?;
    Ok(())
}

/// The same as `save` and `clear` for a request with a key. The zone has to be one that
/// PostgreSQL knows.
pub(crate) async fn save_once(
    writer: &PgPool,
    user: &str,
    name: &str,
    spot: Spot,
    zone: &str,
    (key, hash): Receipt,
) -> Result<Change, Error> {
    let save = scalar(
        "SELECT public.kamille_api_save_weather_place($1,$2,
           (statement_timestamp() AT TIME ZONE $3)::date,$4,$5,$6,$7,$8)",
    );
    let save = save.bind(user).bind(Uuid::new_v4()).bind(zone).bind(name);
    let save = save.bind(spot.lat).bind(spot.lon).bind(key).bind(hash);
    let mut tx = writer.begin().await?;
    let saved = save.fetch_one(&mut *tx).await;
    once(tx, saved, 200).await
}
pub(crate) async fn clear_once(
    writer: &PgPool,
    user: &str,
    (key, hash): Receipt,
) -> Result<Change, Error> {
    let clear = scalar("SELECT public.kamille_api_clear_weather($1,$2,$3,$4)");
    let clear = clear.bind(user).bind(Uuid::new_v4()).bind(key).bind(hash);
    let mut tx = writer.begin().await?;
    let cleared = clear.fetch_one(&mut *tx).await;
    once(tx, cleared, 204).await
}

/// Checks the receipt before the change is committed.
async fn once(
    tx: Transaction<'_, Postgres>,
    answer: sqlx::Result<Value>,
    status: u16,
) -> Result<Change, Error> {
    let value = match answer {
        Err(e) if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("K0002") => {
            return Ok(Change::KeyReused);
        }
        answer => answer?,
    };
    let change = receipt(&value, status).ok_or(Error::Unusable)?;
    tx.commit().await?;
    Ok(change)
}
fn receipt(value: &Value, status: u16) -> Option<Change> {
    let replayed = value["replayed"].as_bool()?;
    let whole = *value == json!({"status":status,"result":null,"replayed":replayed});
    whole.then_some(if replayed {
        Change::Replayed
    } else {
        Change::Saved
    })
}

/// A place where somebody lives now.
pub(crate) struct Home {
    pub spot: Spot,
    pub yesterday: NaiveDate,
    /// The last reading of yesterday is missing and it is time to ask again.
    pub due: bool,
}

pub(crate) async fn homes(worker: &PgPool) -> Result<Vec<Home>, Error> {
    let homes = record::<(i32, i32, NaiveDate, bool)>(
        "SELECT lat,lon,yesterday,due FROM public.kamille_worker_weather_plan()",
    );
    let homes = homes.fetch_all(worker).await?.into_iter();
    Ok(homes
        .map(|(lat, lon, yesterday, due)| Home {
            spot: Spot { lat, lon },
            yesterday,
            due,
        })
        .collect())
}

/// Store an answer for everybody who lives there.
pub(crate) async fn store_home(worker: &PgPool, forecast: &Forecast) -> Result<(), Error> {
    command("SELECT public.kamille_worker_weather_store($1)")
        .bind(Json(forecast))
        .execute(worker)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_has_to_be_the_expected_one() {
        let value = |replayed| json!({"status":204,"result":null,"replayed":replayed});
        assert!(matches!(receipt(&value(true), 204), Some(Change::Replayed)));
        assert!(matches!(receipt(&value(false), 204), Some(Change::Saved)));
        assert!(receipt(&value(true), 200).is_none());
        let other = json!({"status":204,"result":{"id":"x"},"replayed":true});
        assert!(receipt(&other, 204).is_none());
        assert!(receipt(&json!({"success":true}), 200).is_none());
    }
}
