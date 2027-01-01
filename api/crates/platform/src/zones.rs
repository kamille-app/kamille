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

/// The day it is for an account now, in its own zone or else in UTC. The SQL functions
/// that keep a day for an account fall back to UTC as well, so `TZ` does not count here.
pub async fn account_day(pool: &PgPool, user: &str) -> Result<NaiveDate, Error> {
    Ok(day_in(pool, user, None).await?)
}

/// The day it is now in a requested zone, or else in that of the account, or else in UTC.
pub async fn day_in(pool: &PgPool, user: &str, zone: Option<&str>) -> sqlx::Result<NaiveDate> {
    let mut name = None;
    if let Some(zone) = zone {
        name = zone_name(pool, zone).await?;
    }
    if name.is_none()
        && let Some(zone) = stored_zone(pool, user).await?
    {
        name = zone_name(pool, &zone).await?;
    }
    today(pool, name.as_deref().unwrap_or("UTC")).await
}

/// The name to give to PostgreSQL for the zone that somebody wrote, or nothing if there is
/// no such zone. Every helper here goes by it, because `AT TIME ZONE` takes more than names:
/// abbreviations such as `IST`, and `+05:30`, which it reads as west of Greenwich.
pub async fn zone_name(pool: &PgPool, zone: &str) -> sqlx::Result<Option<String>> {
    let lower = zone.to_ascii_lowercase();
    let name = match lower.as_str() {
        "utc" => return Ok(Some("UTC".into())),
        // `AT TIME ZONE` takes these four for abbreviations and then leaves out their
        // summer time, so name a city with the same clock.
        "cet" | "met" => "Europe/Brussels",
        "eet" => "Europe/Athens",
        "wet" => "Europe/Lisbon",
        // Files beside the zones, which no browser or phone knows.
        "localtime" | "factory" | "posixrules" => return Ok(None),
        _ if lower.starts_with("posix/") || lower.starts_with("right/") => return Ok(None),
        _ => zone,
    };
    if !zone_shape(name) {
        return Ok(None);
    }
    scalar("SELECT name FROM pg_timezone_names WHERE lower(name)=lower($1) LIMIT 1")
        .bind(name)
        .fetch_optional(pool)
        .await
}

/// The stored zone, or else that of the server, or else UTC: as it was written and as
/// PostgreSQL reads it.
async fn usual_zone(pool: &PgPool, stored: Option<&str>) -> sqlx::Result<(String, String)> {
    let server = std::env::var("TZ").ok();
    for zone in [stored, server.as_deref()].into_iter().flatten() {
        if let Some(name) = zone_name(pool, zone).await? {
            return Ok((zone.into(), name));
        }
    }
    Ok(("UTC".into(), "UTC".into()))
}

/// The zone for a page: the requested one, or else that of the account, or else that of the
/// server, or else UTC, as it was written and as PostgreSQL reads it. It passes over a zone
/// that does not exist, so that a page never fails because of it.
pub async fn page_zone(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> sqlx::Result<(String, String)> {
    if let Some(zone) = requested
        && let Some(name) = zone_name(pool, zone).await?
    {
        return Ok((zone.into(), name));
    }
    usual_zone(pool, stored_zone(pool, user).await?.as_deref()).await
}

/// The zone for a page as PostgreSQL reads it, for a caller that has read the stored one.
pub async fn viewer_zone(
    pool: &PgPool,
    requested: Option<&str>,
    stored: Option<&str>,
) -> sqlx::Result<String> {
    if let Some(zone) = requested
        && let Some(name) = zone_name(pool, js_trim(zone)).await?
    {
        return Ok(name);
    }
    Ok(usual_zone(pool, stored).await?.1)
}

/// The zone for a page as PostgreSQL reads it, and the days of two times there, for the
/// bounds of a range and for what is in it.
pub async fn days_of(
    pool: &PgPool,
    user: &str,
    from: NaiveDateTime,
    to: NaiveDateTime,
    requested: Option<&str>,
) -> sqlx::Result<(String, NaiveDate, NaiveDate)> {
    let (_, zone) = page_zone(pool, user, requested).await?;
    record(
        "SELECT $1::text, (($2::timestamp AT TIME ZONE 'UTC') AT TIME ZONE $1)::date,
                          (($3::timestamp AT TIME ZONE 'UTC') AT TIME ZONE $1)::date",
    )
    .bind(zone)
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await
}

/// The day it is now in a zone with the name that `zone_name` gives it.
pub async fn today(pool: &PgPool, name: &str) -> sqlx::Result<NaiveDate> {
    scalar("SELECT (now() AT TIME ZONE $1)::date")
        .bind(name)
        .fetch_one(pool)
        .await
}

/// The day it is now in the zone for a page, and that zone as it was written.
pub async fn day_for(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<(NaiveDate, String), Error> {
    let (zone, name) = page_zone(pool, user, requested).await?;
    Ok((today(pool, &name).await?, zone))
}

/// The name of the requested zone, or nothing if there is no such zone. Without a
/// request, the zone of the account.
pub async fn app_zone(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<Option<String>, Error> {
    Ok(match requested {
        Some(zone) => zone_name(pool, zone).await?,
        None => Some(page_zone(pool, user, None).await?.1),
    })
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
    let stored = match requested {
        Some(_) => None,
        None => stored_zone(pool, user).await?,
    };
    if let Some(zone) = requested.or(stored.as_deref())
        && let Some(offset) = fixed_offset(zone)
    {
        return Ok(Some((zone.into(), offset)));
    }
    Ok(match requested {
        Some(zone) => zone_name(pool, zone).await?.map(|name| (zone.into(), name)),
        None => Some(usual_zone(pool, stored.as_deref()).await?),
    })
}

/// The day it is now in that zone, and the zone as it was written.
pub async fn mobile_day(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<Option<(NaiveDate, String)>, Error> {
    let Some((zone, name)) = mobile_zone(pool, user, requested).await? else {
        return Ok(None);
    };
    Ok(Some((today(pool, &name).await?, zone)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `api/parity/ci.sh` runs this with the login of the reader.
    mod database {
        use super::*;
        use sqlx::Connection;

        async fn reader() -> PgPool {
            let password = std::env::var("READER_PARITY_DB_PASSWORD").unwrap();
            let login = format!("kamille_parity_reader:{password}");
            let port = std::env::var("PARITY_DB_PORT").unwrap();
            PgPool::connect(&format!(
                "postgres://{login}@127.0.0.1:{port}/kamille_api_test"
            ))
            .await
            .unwrap()
        }

        /// The clock of a zone by its own rules. Unlike `AT TIME ZONE`, a session does not
        /// take its zone for an abbreviation.
        async fn clock(pool: &PgPool, zone: &str) -> Vec<NaiveDateTime> {
            let mut session = pool.acquire().await.unwrap();
            let mut session = session.begin().await.unwrap();
            sqlx::query("SELECT set_config('timezone',$1,true)")
                .bind(zone)
                .execute(&mut *session)
                .await
                .unwrap();
            sqlx::query_scalar(
                "SELECT t::timestamp FROM generate_series(timestamptz '2000-01-01 12:00Z','2031-01-01','240 hours') t",
            )
            .fetch_all(&mut *session)
            .await
            .unwrap()
        }

        #[tokio::test]
        #[ignore = "needs the database of api/parity/ci.sh"]
        async fn every_zone_keeps_its_name_and_clock() {
            let pool = reader().await;
            let names: Vec<String> = sqlx::query_scalar(
                "SELECT name FROM pg_timezone_names WHERE name !~ '^(posix|right)/' ORDER BY name",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            assert!(names.len() > 400);
            let mut renamed = vec![];
            let mut refused = vec![];
            for name in &names {
                let Some(known) = zone_name(&pool, name).await.unwrap() else {
                    refused.push(name.as_str());
                    continue;
                };
                if known != *name {
                    renamed.push((name.as_str(), known.clone()));
                }
                let used: Vec<NaiveDateTime> = sqlx::query_scalar(
                    "SELECT t AT TIME ZONE $1 FROM generate_series(timestamptz '2000-01-01 12:00Z','2031-01-01','240 hours') t",
                )
                .bind(&known)
                .fetch_all(&pool)
                .await
                .unwrap();
                assert!(
                    used == clock(&pool, name).await,
                    "AT TIME ZONE '{known}' has another clock than the zone {name}. If zone_name did \
                     not change, the zone data of the database did, so this is no fault in the \
                     code. Give {name} a city with the same clock in zone_name, and change the \
                     list of cities below."
                );
            }
            let cities = [
                ("CET", "Europe/Brussels"),
                ("EET", "Europe/Athens"),
                ("MET", "Europe/Brussels"),
                ("WET", "Europe/Lisbon"),
            ];
            let renamed: Vec<_> = renamed.iter().map(|(a, b)| (*a, b.as_str())).collect();
            for (name, city) in cities {
                assert!(
                    names.iter().any(|known| known == name),
                    "The zone data of this database has no {name}. That is no fault in the code, \
                     which uses {city} for it. Some systems keep the old names in a package of \
                     their own, such as tzdata-legacy: install it where this test runs."
                );
            }
            assert_eq!(renamed, cities, "zone_name has another name for a zone");
            // Some systems have more of these files.
            let files = ["Factory", "localtime", "posixrules"];
            assert!(
                refused.iter().all(|name| files.contains(name)),
                "{refused:?}"
            );
        }
    }
}
