//! What the reader login may see of a library: no details, only IDs and times.
use super::Error;
use crate::core::time::Position;
use chrono::{DateTime, NaiveDateTime, Utc};
use kamille_platform::database::PREPARE;
use serde_json::Value;
use sqlx::PgPool;

/// When it was, the track, and until when the row may be shown.
pub(crate) type Play = (DateTime<Utc>, String, DateTime<Utc>);

/// Newest first. At the same time, the higher track ID comes first.
pub(crate) async fn plays(
    pool: &PgPool,
    user: &str,
    binding: &str,
    since: DateTime<Utc>,
    before: Option<Position<'_>>,
    limit: u32,
) -> Result<Vec<Play>, Error> {
    Ok(sqlx::query_as(
        "SELECT played_at,track_id,expires_at FROM public.kamille_api_music_plays
           WHERE user_id=$1 AND binding=$2 AND played_at>$3
             AND ($4::timestamptz IS NULL OR played_at<$4 OR (played_at=$4 AND track_id<$5))
           ORDER BY played_at DESC,track_id DESC LIMIT $6",
    )
    .bind(user)
    .bind(binding)
    .bind(since)
    .bind(before.map(|p| p.0))
    .bind(before.and_then(|p| p.1))
    .bind(i64::from(limit))
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?)
}

/// How far each playlist is read, in the order of the library.
pub(crate) async fn playlists(
    pool: &PgPool,
    user: &str,
    binding: &str,
) -> Result<Vec<(String, Value)>, Error> {
    Ok(sqlx::query_as(
        "SELECT playlist_id,jsonb_build_object(
            'listed',floor(extract(epoch FROM listed_until)*1000),
            'read',floor(extract(epoch FROM read_until)*1000),
            'count',item_count,'refused',refused,'complete',complete,'stored',stored)
         FROM public.kamille_api_music_playlists WHERE user_id=$1 AND binding=$2
         ORDER BY position NULLS FIRST,playlist_id",
    )
    .bind(user)
    .bind(binding)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?)
}

/// The same for one playlist, or null if it is not in the library.
pub(crate) async fn playlist(
    pool: &PgPool,
    user: &str,
    binding: &str,
    id: &str,
) -> Result<Value, Error> {
    let found: Option<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object(
          'listed',floor(extract(epoch FROM listed_until)*1000),'read',floor(extract(epoch FROM read_until)*1000),
          'count',item_count,'refused',refused,'complete',complete,'refreshing',refreshing,'stored',stored)
          FROM public.kamille_api_music_playlists WHERE user_id=$1 AND binding=$2 AND playlist_id=$3",
    )
    .bind(user)
    .bind(binding)
    .bind(id)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await?;
    Ok(found.unwrap_or(Value::Null))
}

/// The playlists in the order of the library, liked songs first.
pub(crate) async fn playlist_ids(
    pool: &PgPool,
    user: &str,
    binding: &str,
) -> Result<Vec<String>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT playlist_id FROM public.kamille_api_music_playlists
            WHERE user_id=$1 AND binding=$2 ORDER BY position NULLS FIRST,playlist_id",
    )
    .bind(user)
    .bind(binding)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?)
}

/// The status of a connection, and whether the feed shows playlists and liked
/// songs. Liked songs follow the playlists until they have a switch of their own.
pub(crate) async fn sharing(
    pool: &PgPool,
    user: &str,
) -> Result<Option<(String, bool, Option<bool>)>, Error> {
    Ok(sqlx::query_as(
        "SELECT status, shares_playlists, liked_enabled
           FROM public.kamille_api_music_connection WHERE user_id = $1",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await?)
}

/// When a connected account was last read, in UTC.
pub(crate) async fn last_synced(pool: &PgPool, user: &str) -> Result<Option<NaiveDateTime>, Error> {
    let at: Option<Option<NaiveDateTime>> = sqlx::query_scalar(
        "SELECT last_synced_at FROM public.kamille_api_music_connection
          WHERE user_id=$1 AND status='connected'",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await?;
    Ok(at.flatten())
}

#[cfg(all(test, feature = "queue-rehearsal"))]
mod database;
