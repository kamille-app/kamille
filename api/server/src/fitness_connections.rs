//! Read-only mobile fitness status and history. Provider refreshes, raw
//! errors and legacy stats stay with the authenticated Bun handler.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{NaiveDateTime, Utc};
use kamille_platform::connections as platform;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{ApiError, database::PREPARE};

/// The connections of an account as the app shows them, with what disconnecting Strava
/// would erase.
pub(crate) async fn connections(
    pool: &PgPool,
    user: &str,
    services: &[&str],
) -> Result<Vec<Value>, ApiError> {
    let now = Utc::now().naive_utc();
    let mut items = vec![];
    for connection in platform::connections(pool, user, services)
        .await
        .map_err(ApiError::mobile)?
    {
        let mut item = connection.full(now);
        if connection.service == "strava" && connection.is_linked() {
            item["erasedOnDisconnect"] =
                stored_strava(pool, user).await.map_err(ApiError::mobile)?;
        }
        items.push(item);
    }
    Ok(items)
}

/// What disconnecting Strava would erase.
async fn stored_strava(pool: &PgPool, user: &str) -> Result<Value, sqlx::Error> {
    let (workouts, deleted, photos) = sqlx::query_as::<_, (i64, i64, i64)>(
        "SELECT count(*),
                count(*) FILTER (WHERE deleted_at IS NOT NULL OR status = 'deleted'),
                (SELECT count(*) FROM public.strava_activity_photos WHERE user_id = $1)
           FROM public.activities
          WHERE user_id = $1 AND provider_slug = 'strava'",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await?;
    Ok(json!({"workoutCount":workouts,"deletedWorkoutCount":deleted,"photoCount":photos}))
}

pub(crate) type Cursor = (NaiveDateTime, Uuid);
const TIME: &str = "%Y-%m-%dT%H:%M:%S%.6f";

pub(crate) fn encode((time, id): Cursor) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}|{id}", time.format(TIME)))
}

pub(crate) fn decode(raw: &str) -> Option<Cursor> {
    // 26 timestamp bytes, one separator and 36 UUID bytes. Buffer.from
    // also ignores one dangling base64 digit after the last complete group.
    if !(84..=85).contains(&raw.len())
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(&raw[..84]).ok()?;
    let (time, id) = std::str::from_utf8(&bytes).ok()?.split_once('|')?;
    let date = NaiveDateTime::parse_from_str(time, TIME).ok()?;
    if time != date.format(TIME).to_string()
        || time.starts_with("0000")
        || time.contains(":60.")
        || id.len() != 36
    {
        return None;
    }
    Some((date, Uuid::parse_str(id).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_cursor_preserves_microseconds_and_normalizes_uuid_case() {
        let raw = "2026-03-22T14:00:02.123456|AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA";
        let pair = decode(&URL_SAFE_NO_PAD.encode(raw)).unwrap();
        assert_eq!(encode(pair), URL_SAFE_NO_PAD.encode(raw.replace('A', "a")));
        assert!(decode("wrong").is_none());
    }
}
