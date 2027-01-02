//! Only the saved place rounded to tenths goes to Open-Meteo. Don't hold a
//! DB connection while waiting, and serve stale data on provider failure.
use crate::{
    core::{
        forecast::{Ask, LONGEST, asks},
        places::{search_text, web_places},
        weather::{Spot, days, settings, tenths},
    },
    outbound::{forecast, places, weather},
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::Utc;
use kamille_platform::{
    contract::Repeat, database::Error, input::Input, reply::ApiError, request::Writer,
};
use kamille_shared::{auth::User, dates::web_date, pagination::param, text::js_trim};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/weather", get(range))
        .route("/api/weather/places", get(search))
        .route("/api/settings/weather", get(read).put(save).delete(clear))
}
/// A repeat is always safe: these routes read, or set the same again.
fn failure(error: Error, message: &'static str) -> ApiError {
    ApiError::database(error, message).repeat(Repeat::Safe)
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
fn unsaved(error: Error) -> ApiError {
    failure(error, "Could not save weather")
}
type Reply = Result<Json<Value>, ApiError>;

async fn read(State(pool): State<PgPool>, Extension(user): Extension<User>) -> Reply {
    let failed = |error| failure(error, "Failed to load weather settings");
    let place = weather::place(&pool, &user.id).await.map_err(failed)?;
    let unit = weather::unit(&pool, &user.id).await;
    Ok(Json(settings(place, unit.map_err(failed)?)))
}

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
    let zone = f
        .get("timeZone")
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_str()
                .filter(|s| s.encode_utf16().count() <= 64)
                .ok_or_else(bad)
        })
        .transpose()?;
    let writer = writer(&w)?;
    let mut place = None;
    if let Some(p) = f.get("place") {
        let name = p["name"]
            .as_str()
            .filter(|s| s.encode_utf16().count() <= 200)
            .map(js_trim)
            .ok_or_else(bad)?;
        let name = if name.is_empty() { "My location" } else { name };
        let degrees = |key: &str, max| {
            let degrees = p[key].as_f64();
            degrees.and_then(|n| tenths(n, max)).ok_or_else(bad)
        };
        let lat = degrees("latitude", 90.)?;
        let lon = degrees("longitude", 180.)?;
        place = Some((name, Spot { lat, lon }));
    }
    weather::save(&pool, writer, &user.id, place, zone.map(js_trim), unit)
        .await
        .map_err(unsaved)?;
    read(State(pool), Extension(user)).await
}

async fn clear(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(w): Extension<Writer>,
) -> Reply {
    let cleared = weather::clear(writer(&w)?, &user.id).await;
    cleared.map_err(unsaved)?;
    read(State(pool), Extension(user)).await
}

/// The sign-in check of the server counts these requests.
async fn search(Query(query): Query<Vec<(String, String)>>) -> Response {
    let Some(text) = search_text(param(&query, "q").unwrap_or("")) else {
        return Json(web_places(&[])).into_response();
    };
    if let Some(found) = places::search(&text).await {
        return Json(web_places(&found)).into_response();
    }
    (
        StatusCode::BAD_GATEWAY,
        Json(json!({"error":"Place search is unavailable right now"})),
    )
        .into_response()
}

/// What somebody asked for in the last minute and did not get yet. Nobody asks again for it
/// before the minute is over.
static WAITING: LazyLock<Mutex<HashMap<Ask, Instant>>> = LazyLock::new(Default::default);
/// Leaves only those that it is time to ask for, and notes them.
fn take(asks: &mut Vec<Ask>) {
    let mut waiting = WAITING.lock().unwrap();
    let now = Instant::now();
    waiting.retain(|_, until| *until > now);
    asks.retain(|ask| waiting.len() < 256 && !waiting.contains_key(ask));
    asks.truncate(256 - waiting.len());
    for ask in asks {
        waiting.insert(*ask, now + Duration::from_secs(60));
    }
}
async fn refresh(writer: PgPool, user: String, asks: Vec<Ask>) {
    for ask in asks {
        if let Some(found) = forecast::fetch(&ask, Utc::now().naive_utc()).await
            && weather::store(&writer, &user, &found).await.is_ok()
        {
            WAITING.lock().unwrap().remove(&ask);
        }
    }
}

async fn range(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    Query(query): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let refused = |details: Value| (StatusCode::BAD_REQUEST, Json(details)).into_response();
    let day = |key: &str| {
        param(&query, key)
            .filter(|s| !s.is_empty())
            .map(web_date)
            .transpose()
    };
    let (start, end) = match (day("start"), day("end")) {
        (Err(details), _) | (_, Err(details)) => {
            return Ok(refused(
                json!({"error":"Invalid request data","details":details}),
            ));
        }
        (Ok(Some(start)), Ok(Some(end))) if start <= end => (start, end),
        _ => {
            return Ok(refused(json!({"error":"Pass start and end as YYYY-MM-DD"})));
        }
    };
    if (end - start).num_days() >= LONGEST {
        return Ok(refused(
            json!({"error":"Ask for at most 42 days at a time"}),
        ));
    }
    let mut late = false;
    if let Some(writer) = writer {
        let gaps = weather::gaps(&writer, &user.id, start, end).await;
        let (mut asks, missing) = asks(gaps.map_err(unsaved)?, Utc::now());
        take(&mut asks);
        if !asks.is_empty() {
            // It goes on when nobody waits for it any more.
            let task = tokio::spawn(refresh(writer, user.id.clone(), asks));
            let wait = Duration::from_millis(if missing { 3000 } else { 800 });
            late = tokio::time::timeout(wait, task).await.is_err();
        }
    }
    let failed = |error| failure(error, "Failed to load weather");
    let (name, found) = weather::days(&pool, &user.id, start, end)
        .await
        .map_err(failed)?;
    let unit = weather::unit(&pool, &user.id).await;
    Ok(Json(days(name, unit.map_err(failed)?, found, late)).into_response())
}
