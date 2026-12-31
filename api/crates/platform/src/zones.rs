//! The time zone and local day a request is about.
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use kamille_shared::{dates::zone_shape, pagination::param, text::js_trim};
use serde_json::json;
use sqlx::PgPool;

use crate::{
    database::PREPARE,
    reply::{ApiError, invalid},
};

type Params = Vec<(String, String)>;

pub async fn app_zone(pool: &PgPool, user: &str, params: &Params) -> Result<String, Response> {
    let err = |e| ApiError::mobile(e).into_response();
    if let Some(zone) = param(params, "timeZone") {
        if zone_shape(zone) && let Some(name)=sqlx::query_scalar::<_,String>("SELECT name FROM pg_timezone_names WHERE lower(name)=lower($1) AND name NOT LIKE 'posix/%' AND name NOT LIKE 'right/%' LIMIT 1").bind(zone).persistent(*PREPARE).fetch_optional(pool).await.map_err(err)?{
            return Ok(name);
        }
        return Err(invalid(vec![
            json!({"path":"timeZone","message":"timeZone must be a name such as Europe/Oslo"}),
        ]));
    }
    let stored = sqlx::query_scalar::<_, Option<String>>(
        "SELECT preferences->>'timezone' FROM user_preferences WHERE user_id=$1",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(err)?
    .flatten();
    Ok(viewer_zone(pool, None, stored.as_deref())
        .await
        .map_err(err)?
        .unwrap_or_else(|| "UTC".into()))
}

// Match the browser-first zone choice. Defer ambiguous aliases and names
// that require Intl validation. Never interpolate a zone into SQL.
pub async fn viewer_zone(
    pool: &PgPool,
    requested: Option<&str>,
    stored: Option<&str>,
) -> Result<Option<String>, sqlx::Error> {
    let allowed = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_+-/".contains(&c))
    };
    let server = std::env::var("TZ").ok();
    let zone = requested
        .map(js_trim)
        .filter(|s| s.len() <= 64 && allowed(s))
        .or(stored.filter(|s| allowed(s)))
        .or(server.as_deref().filter(|s| allowed(s)))
        .unwrap_or("UTC");
    if zone.eq_ignore_ascii_case("UTC") {
        return Ok(Some("UTC".into()));
    }
    if !matches!(
        zone.split('/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "africa"
            | "america"
            | "antarctica"
            | "arctic"
            | "asia"
            | "atlantic"
            | "australia"
            | "europe"
            | "indian"
            | "pacific"
            | "etc"
    ) {
        return Ok(None);
    }
    sqlx::query_scalar("SELECT name FROM pg_timezone_names WHERE lower(name)=lower($1) LIMIT 1")
        .bind(zone)
        .persistent(*PREPARE)
        .fetch_optional(pool)
        .await
}

// Prefer the device's zone, then the stored zone, then the server zone.
// Let Bun's Intl implementation handle aliases, offsets and invalid input,
// including its validation issue ordering when multiple fields are invalid.
pub async fn day_for(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<(NaiveDate, String), Response> {
    if requested.is_some_and(|v| v.len() > 64 || v.contains('\0')) {
        return Err(StatusCode::NO_CONTENT.into_response());
    }
    let server_zone = std::env::var("TZ")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "UTC".into());
    let (today, zone) = sqlx::query_as::<_, (Option<NaiveDate>, String)>(
        "WITH viewer AS (
             SELECT coalesce($2::text, (SELECT preferences ->> 'timezone'
                 FROM user_preferences WHERE user_id = $1), $3::text) AS zone
         )
         SELECT CASE WHEN upper(zone) = 'UTC' THEN (now() AT TIME ZONE 'UTC')::date
                     WHEN zone ~* '^(Africa|America|Antarctica|Arctic|Asia|Atlantic|Australia|Europe|Indian|Pacific|Etc)/'
                     THEN (SELECT (now() AT TIME ZONE z.name)::date FROM pg_timezone_names z
                           WHERE lower(z.name) = lower(zone) LIMIT 1)
                END, zone FROM viewer",
    )
    .bind(user)
    .bind(requested)
    .bind(server_zone)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::mobile(e).into_response())?;
    today
        .map(|d| (d, zone))
        .ok_or_else(|| StatusCode::NO_CONTENT.into_response())
}

// Intl accepts ±HH and ±HHMM. PostgreSQL interprets a fixed POSIX zone
// with the opposite sign. Keep the client's spelling for the wire format.
fn fixed_offset(zone: &str) -> Option<String> {
    let sign = match zone.as_bytes().first()? {
        b'+' => '-',
        b'-' => '+',
        _ => return None,
    };
    if !matches!(zone.len(), 3 | 5) || !zone[1..].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let h = zone[1..3].parse::<u8>().ok()?;
    let m = if zone.len() == 5 {
        zone[3..].parse::<u8>().ok()?
    } else {
        0
    };
    (h < 24 && m < 60).then(|| format!("UTC{sign}{h:02}:{m:02}"))
}

pub async fn mobile_zone(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<Option<(String, String)>, sqlx::Error> {
    let stored = if requested.is_none() {
        sqlx::query_scalar::<_, Option<String>>(
            "SELECT preferences->>'timezone' FROM user_preferences WHERE user_id=$1",
        )
        .bind(user)
        .persistent(*PREPARE)
        .fetch_optional(pool)
        .await?
        .flatten()
    } else {
        None
    };
    let server = std::env::var("TZ").ok();
    for z in requested
        .into_iter()
        .chain(stored.as_deref())
        .chain(server.as_deref())
        .chain(Some("UTC"))
    {
        if z.eq_ignore_ascii_case("UTC") {
            return Ok(Some((z.into(), "UTC".into())));
        }
        if let Some(offset) = fixed_offset(z) {
            return Ok(Some((z.into(), offset)));
        }
        if (1..=64).contains(&z.len())
            && z.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_+-/".contains(&b))
            && !matches!(
                z.to_ascii_lowercase().as_str(),
                "localtime" | "factory" | "posixrules"
            )
            && !z.to_ascii_lowercase().starts_with("posix/")
            && !z.to_ascii_lowercase().starts_with("right/")
            && let Some(name) = sqlx::query_scalar::<_, String>(
                "SELECT name FROM pg_timezone_names WHERE lower(name)=lower($1) LIMIT 1",
            )
            .bind(z)
            .persistent(*PREPARE)
            .fetch_optional(pool)
            .await?
        {
            return Ok(Some((z.into(), name)));
        }
        if requested.is_some() {
            return Ok(None);
        }
    }
    Ok(None)
}

pub async fn mobile_day<const DIRECT: bool>(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<(NaiveDate, String), Response> {
    if !DIRECT {
        return day_for(pool, user, requested).await;
    }
    let Some((zone, sql_zone)) = mobile_zone(pool, user, requested)
        .await
        .map_err(|e| ApiError::mobile(e).into_response())?
    else {
        return Err(invalid(vec![
            json!({"path":"timeZone","message":"timeZone must be a name such as Europe/Oslo"}),
        ]));
    };
    let day = sqlx::query_scalar("SELECT (now() AT TIME ZONE $1)::date")
        .bind(sql_zone)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::mobile(e).into_response())?;
    Ok((day, zone))
}
