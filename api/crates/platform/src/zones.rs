//! The time zone and local day of an account or a request. `input::zones` answers
//! a request whose zone is wrong.
use crate::database::{Error, record, scalar};
use chrono::{NaiveDate, NaiveDateTime};
use kamille_shared::{dates::zone_shape, text::js_trim};
use sqlx::PgPool;

/// The zone that an account chose, as it is stored.
pub async fn stored_zone(pool: &PgPool, user: &str) -> sqlx::Result<Option<String>> {
    let stored: Option<Option<String>> =
        scalar("SELECT preferences->>'timezone' FROM user_preferences WHERE user_id=$1")
            .bind(user)
            .fetch_optional(pool)
            .await?;
    Ok(stored.flatten())
}

/// The day it is for an account now. Without a zone that PostgreSQL knows, that of UTC.
pub async fn account_day(pool: &PgPool, user: &str) -> Result<NaiveDate, Error> {
    Ok(scalar(
        "SELECT (current_timestamp AT TIME ZONE coalesce((
             SELECT z.name FROM user_preferences p
             JOIN pg_timezone_names z ON lower(z.name) = lower(p.preferences ->> 'timezone')
             WHERE p.user_id = $1 LIMIT 1
         ), 'UTC'))::date",
    )
    .bind(user)
    .fetch_one(pool)
    .await?)
}

/// The day it is now in a requested zone, or else in that of the account, or else in UTC.
pub async fn day_in(pool: &PgPool, user: &str, zone: Option<&str>) -> sqlx::Result<NaiveDate> {
    scalar(
        "SELECT (statement_timestamp() AT TIME ZONE coalesce(
            (SELECT name FROM pg_catalog.pg_timezone_names WHERE lower(name)=lower($1) LIMIT 1),
            (SELECT name FROM pg_catalog.pg_timezone_names z JOIN public.user_preferences p ON lower(z.name)=lower(p.preferences->>'timezone') WHERE p.user_id=$2 LIMIT 1),'UTC'))::date",
    )
    .bind(zone)
    .bind(user)
    .fetch_one(pool)
    .await
}

/// The zone of a request or an account, and the days of two times there, for the bounds
/// of a range and for what is in it. Nothing for an alias or an unknown zone.
pub async fn days_of(
    pool: &PgPool,
    user: &str,
    from: NaiveDateTime,
    to: NaiveDateTime,
    requested: Option<&str>,
) -> sqlx::Result<Option<(String, NaiveDate, NaiveDate)>> {
    if requested.is_some_and(|z| z.len() > 64 || z.contains('\0')) {
        return Ok(None);
    }
    let server = std::env::var("TZ").ok().filter(|s| !s.is_empty());
    record(
        "WITH viewer AS (
            SELECT coalesce($2::text, (SELECT nullif(preferences ->> 'timezone','')
                FROM user_preferences WHERE user_id=$1), $3::text, 'UTC') AS zone
         ), valid AS MATERIALIZED (
            SELECT CASE WHEN upper(zone)='UTC' THEN 'UTC'
                   WHEN zone ~* '^(Africa|America|Antarctica|Arctic|Asia|Atlantic|Australia|Europe|Indian|Pacific|Etc)/'
                   THEN (SELECT name FROM pg_timezone_names WHERE lower(name)=lower(zone) LIMIT 1)
                   END AS name FROM viewer
         )
         SELECT name, (($4::timestamp AT TIME ZONE 'UTC') AT TIME ZONE name)::date,
                      (($5::timestamp AT TIME ZONE 'UTC') AT TIME ZONE name)::date
         FROM valid WHERE name IS NOT NULL",
    )
    .bind(user)
    .bind(requested)
    .bind(server)
    .bind(from)
    .bind(to)
    .fetch_optional(pool)
    .await
}

/// The name of the requested zone, or nothing if there is no such zone. Without a
/// request, the zone of the account.
pub async fn app_zone(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<Option<String>, Error> {
    if let Some(zone) = requested {
        if !zone_shape(zone) {
            return Ok(None);
        }
        return Ok(scalar("SELECT name FROM pg_timezone_names WHERE lower(name)=lower($1) AND name NOT LIKE 'posix/%' AND name NOT LIKE 'right/%' LIMIT 1")
            .bind(zone)
            .fetch_optional(pool)
            .await?);
    }
    let stored = stored_zone(pool, user).await?;
    let zone = viewer_zone(pool, None, stored.as_deref()).await?;
    Ok(Some(zone.unwrap_or_else(|| "UTC".into())))
}

// Match the browser-first zone choice. Defer ambiguous aliases and names
// that require Intl validation. Never interpolate a zone into SQL.
pub async fn viewer_zone(
    pool: &PgPool,
    requested: Option<&str>,
    stored: Option<&str>,
) -> sqlx::Result<Option<String>> {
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
    scalar("SELECT name FROM pg_timezone_names WHERE lower(name)=lower($1) LIMIT 1")
        .bind(zone)
        .fetch_optional(pool)
        .await
}

// Prefer the device's zone, then the stored zone, then the server zone.
// Let Bun's Intl implementation handle aliases, offsets and invalid input,
// including its validation issue ordering when multiple fields are invalid.
// Nothing means that this service cannot tell the day.
pub async fn day_for(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<Option<(NaiveDate, String)>, Error> {
    if requested.is_some_and(|v| v.len() > 64 || v.contains('\0')) {
        return Ok(None);
    }
    let server_zone = std::env::var("TZ")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "UTC".into());
    let (today, zone): (Option<NaiveDate>, String) = record(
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
    .fetch_one(pool)
    .await?;
    Ok(today.map(|day| (day, zone)))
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

/// The requested zone, or else that of the account, as it was written and as
/// PostgreSQL reads it. Nothing if there is no such zone.
pub async fn mobile_zone(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<Option<(String, String)>, Error> {
    let stored = if requested.is_none() {
        stored_zone(pool, user).await?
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
            && let Some(name) =
                scalar("SELECT name FROM pg_timezone_names WHERE lower(name)=lower($1) LIMIT 1")
                    .bind(z)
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

/// The day it is now in that zone, and the zone as it was written.
pub async fn mobile_day(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<Option<(NaiveDate, String)>, Error> {
    let Some((zone, sql_zone)) = mobile_zone(pool, user, requested).await? else {
        return Ok(None);
    };
    let day = scalar("SELECT (now() AT TIME ZONE $1)::date")
        .bind(sql_zone)
        .fetch_one(pool)
        .await?;
    Ok(Some((day, zone)))
}
