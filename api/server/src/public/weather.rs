//! Only the saved place rounded to tenths goes to Open-Meteo. Don't hold a
//! DB connection while waiting, and serve stale data on provider failure.
use super::{Repeat, Writer, input::Input};
use crate::{ApiError, User, database::PREPARE, js_trim, pagination::param, settings, web_date};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::Response,
    routing::{get, put},
};
use chrono::{NaiveDate, TimeDelta, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/weather", get(range))
        .route("/api/weather/places", get(crate::place_search::places))
        .route("/api/settings/weather", put(save).delete(clear))
}
fn bad() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}
fn writer(w: &Writer) -> Result<&PgPool, ApiError> {
    w.0.as_ref().ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Weather unavailable",
    ))
}
/// The same change again sets the same place and unit, also when it was saved and
/// only the answer could not be read.
fn again(e: ApiError) -> ApiError {
    e.repeat(Repeat::Safe)
}
fn db(e: sqlx::Error) -> ApiError {
    again(ApiError::database(e, "Could not save weather"))
}
type Reply = Result<Json<settings::WeatherResponse>, ApiError>;
async fn save(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(w): Extension<Writer>,
    input: Input<false>,
) -> Reply {
    let f = input.fields;
    let unit = f
        .get("temperatureUnit")
        .map(|v| {
            v.as_str()
                .filter(|u| matches!(*u, "c" | "f"))
                .ok_or_else(bad)
        })
        .transpose()?;
    let tz = f
        .get("timeZone")
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_str()
                .filter(|s| s.encode_utf16().count() <= 64)
                .ok_or_else(bad)
        })
        .transpose()?;
    let mut tx = writer(&w)?.begin().await.map_err(db)?;
    if let Some(p) = f.get("place") {
        let name = p["name"]
            .as_str()
            .filter(|s| s.encode_utf16().count() <= 200)
            .map(js_trim)
            .ok_or_else(bad)?;
        let name = if name.is_empty() { "My location" } else { name };
        let coord = |k: &str, max: f64| {
            p[k].as_f64()
                .filter(|n| n.abs() <= max)
                .map(|n| (n * 10. + 0.5).floor() as i32)
                .ok_or_else(bad)
        };
        let lat = coord("latitude", 90.)?;
        let lon = coord("longitude", 180.)?;
        let today:NaiveDate=sqlx::query_scalar("SELECT (statement_timestamp() AT TIME ZONE coalesce(
            (SELECT name FROM pg_catalog.pg_timezone_names WHERE lower(name)=lower($1) LIMIT 1),
            (SELECT name FROM pg_catalog.pg_timezone_names z JOIN public.user_preferences p ON lower(z.name)=lower(p.preferences->>'timezone') WHERE p.user_id=$2 LIMIT 1),'UTC'))::date")
            .bind(tz.map(js_trim)).bind(&user.id).persistent(*PREPARE).fetch_one(&pool).await.map_err(db)?;
        sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_save_weather_place($1,$2,$3,$4,$5,$6,NULL,NULL)",
        )
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(today)
        .bind(name)
        .bind(lat)
        .bind(lon)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;
    }
    if let Some(unit) = unit {
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_direct_weather($1,$2,'unit',$3)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(json!({"unit":unit}))
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
    }
    tx.commit().await.map_err(db)?;
    settings::weather(State(pool), Extension(user))
        .await
        .map_err(again)
}
async fn clear(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(w): Extension<Writer>,
) -> Reply {
    sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_clear_weather($1,$2,NULL,NULL)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .persistent(*PREPARE)
        .fetch_one(writer(&w)?)
        .await
        .map_err(db)?;
    settings::weather(State(pool), Extension(user))
        .await
        .map_err(again)
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Segment {
    lat: i32,
    lon: i32,
    start: NaiveDate,
    end: NaiveDate,
    archive: bool,
}
static REFRESH: LazyLock<Mutex<HashMap<Segment, Instant>>> = LazyLock::new(Default::default);
fn segment(rows: Vec<(NaiveDate, i32, i32, bool)>) -> (Vec<Segment>, bool) {
    let mut result = Vec::<Segment>::new();
    let mut missing = false;
    for (date, lat, lon, absent) in rows {
        let local = (Utc::now() + TimeDelta::seconds(i64::from(lon) * 24)).date_naive();
        if date < NaiveDate::from_ymd_opt(1940, 1, 1).unwrap() || date > local + TimeDelta::days(14)
        {
            continue;
        }
        missing |= absent;
        let archive = date < local - TimeDelta::days(90);
        if let Some(s) = result
            .iter_mut()
            .find(|s| s.lat == lat && s.lon == lon && s.archive == archive)
        {
            s.end = date;
        } else {
            result.push(Segment {
                lat,
                lon,
                start: date,
                end: date,
                archive,
            });
        }
    }
    (result, missing)
}
async fn range(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(w): Extension<Writer>,
    Query(q): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let date = |key: &str| param(&q, key).and_then(|s| web_date(s).ok());
    let mut late = false;
    if let (Some(start), Some(end)) = (date("start"), date("end"))
        && (0..42).contains(&(end - start).num_days())
        && let Some(pool) = w.0
    {
        let plan: Value =
            sqlx::query_scalar("SELECT public.kamille_api_direct_weather($1,NULL,'plan',$2)")
                .bind(&user.id)
                .bind(json!({"start":start,"end":end}))
                .persistent(*PREPARE)
                .fetch_one(&pool)
                .await
                .map_err(db)?;
        let (mut jobs, missing) = segment(serde_json::from_value(plan).map_err(|_| bad())?);
        {
            let mut recent = REFRESH.lock().unwrap();
            let now = Instant::now();
            recent.retain(|_, until| *until > now);
            jobs.retain(|s| recent.len() < 256 && !recent.contains_key(s));
            jobs.truncate(256 - recent.len());
            for s in &jobs {
                recent.insert(*s, now + Duration::from_secs(60));
            }
        }
        if !jobs.is_empty() {
            let id = user.id.clone();
            let task = tokio::spawn(async move {
                for job in jobs {
                    if job.fetch(&pool, &id).await.is_some() {
                        REFRESH.lock().unwrap().remove(&job);
                    }
                }
            });
            late = tokio::time::timeout(
                Duration::from_millis(if missing { 3000 } else { 800 }),
                task,
            )
            .await
            .is_err();
        }
    }
    settings::load_weather(State(pool), Extension(user), Query(q), late).await
}
impl Segment {
    async fn fetch(&self, pool: &PgPool, user: &str) -> Option<()> {
        let data = kamille_api::weather_provider::fetch(
            self.lat,
            self.lon,
            self.start,
            self.end,
            self.archive,
            Utc::now().naive_utc(),
        )
        .await?;
        sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_direct_weather($1,$2,'store',$3)",
        )
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .ok()?;
        Some(())
    }
}
