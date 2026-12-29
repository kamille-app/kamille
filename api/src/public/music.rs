//! The Music website reads only the signed-in user's active Spotify cache.
//! The worker still owns provider requests and refreshes. No raw account
//! identifiers, grant scopes or encrypted rows reach the web response.
use super::{Writer, crypto::Key};
use crate::{ApiError, User, database::PREPARE, pagination::param};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};

pub(super) mod cache;
mod insights;
pub(super) mod playlists;
use cache::{Cache, Resources};

pub(super) const LIKED: &str = "liked-songs";
const DAY: i64 = 86_400_000;
const FAILED: &str = "Spotify request failed.";
type Params = Vec<(String, String)>;
type Web = Result<Response, ApiError>;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/spotify/data", get(data))
        .route(
            "/api/integrations/spotify/insights",
            get(insights::get_insights),
        )
        .route(
            "/api/integrations/spotify/playlists/{id}",
            get(playlists::playlist),
        )
        .route(
            "/api/integrations/spotify/playlist-search",
            get(playlists::search),
        )
}
fn failed() -> ApiError {
    ApiError::Web(StatusCode::INTERNAL_SERVER_ERROR, FAILED)
}
fn db(e: sqlx::Error) -> ApiError {
    ApiError::database(e, FAILED)
}
fn enabled() -> bool {
    std::env::var("SPOTIFY_INSIGHTS").as_deref() != Ok("off")
}
pub(super) fn days() -> Result<i32, ApiError> {
    let value = std::env::var("SPOTIFY_RETENTION_DAYS").unwrap_or_else(|_| "30".into());
    let n = crate::watching::query_number(&value);
    if !(1.0..=183.0).contains(&n) || n.fract() != 0.0 {
        return Err(failed());
    }
    Ok(n as i32)
}
pub(super) fn now() -> i64 {
    Utc::now().timestamp_millis()
}
pub(super) fn iso(ms: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true))
}
pub(super) fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(super) fn expiry(v: &Value) -> i64 {
    v["expiresAt"].as_i64().unwrap_or(0)
}
pub(super) fn cursor(value: &str) -> Option<(DateTime<Utc>, Option<&str>)> {
    static ISO: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-5][0-9](\.[0-9]+)?Z$")
            .unwrap()
    });
    let (time, track) = match value.split_once('_') {
        None => (value, None),
        Some((t, id)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            (t, Some(id))
        }
        _ => return None,
    };
    if !ISO.is_match(time) {
        return None;
    }
    let ms = DateTime::parse_from_rfc3339(time).ok()?.timestamp_millis();
    Some((DateTime::<Utc>::from_timestamp_millis(ms)?, track))
}
async fn data(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Web {
    let (before, track) = match param(&params, "before") {
        Some(raw) => {
            let (at, id) =
                cursor(raw).ok_or(ApiError::Web(StatusCode::BAD_REQUEST, "Invalid date"))?;
            (Some(at), id)
        }
        None => (None, None),
    };
    let Some(cache) = Cache::load(writer, &user.id).await? else {
        return Ok(Json(Value::Null).into_response());
    };
    let recent = sqlx::query_as::<_, (DateTime<Utc>, String, DateTime<Utc>)>(
        "SELECT played_at,track_id,expires_at FROM public.kamille_api_music_plays
           WHERE user_id=$1 AND binding=$2 AND played_at>$3
             AND ($4::timestamptz IS NULL OR played_at<$4 OR (played_at=$4 AND track_id<$5))
           ORDER BY played_at DESC,track_id DESC LIMIT 101",
    )
    .bind(&user.id)
    .bind(&cache.binding)
    .bind(Utc::now() - chrono::Duration::days(cache.days.into()))
    .bind(before)
    .bind(track)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(db)?;
    let entries = cache.fetch("lists", None, None, 0).await?;
    let read = cache.read(&pool, LIKED).await?;
    let assets = cache
        .resources(
            recent
                .iter()
                .take(100)
                .map(|r| r.1.as_str())
                .chain(rows(&entries).iter().filter_map(|r| r["id"].as_str())),
        )
        .await?;
    // Page by stored plays, even if one of the displayed songs lacks details.
    let next = (recent.len() > 100).then(|| {
        format!(
            "{}_{}",
            recent[99].0.to_rfc3339_opts(SecondsFormat::Millis, true),
            recent[99].1
        )
    });
    let plays = recent
        .iter()
        .take(100)
        .filter_map(|(at, id, until)| {
            let mut item = assets.get("track", id)?;
            let end = expiry(&item)
                .min(until.timestamp_millis())
                .min(at.timestamp_millis() + cache.ttl());
            if end <= now() {
                return None;
            }
            item["playedAt"] = json!(at.to_rfc3339_opts(SecondsFormat::Millis, true));
            item["expiresAt"] = json!(end);
            Some(item)
        })
        .collect::<Vec<_>>();
    let lists = rows(&entries)
        .iter()
        .filter_map(|row| {
            let mut item = assets.get(row["kind"].as_str()?, row["id"].as_str()?)?;
            let end = expiry(&item).min(expiry(row));
            if end <= now() {
                return None;
            }
            item["list"] = row["kind"].clone();
            item["range"] = row["range"].clone();
            item["expiresAt"] = json!(end);
            Some(item)
        })
        .collect::<Vec<_>>();
    let mut liked = cache.liked(&read);
    liked["needsLibraryAccess"] = json!(!cache.library);
    liked["list"] = json!("playlist");
    liked["range"] = json!("all");
    if !cache.current().await? {
        return Ok(Json(Value::Null).into_response());
    }
    Ok(Json(json!({"next":next,"plays":plays,"lists":lists,"likedSongs":liked,"days":cache.days,"insights":enabled()})).into_response())
}
// As with the books and watching shelves, failure on one shelf must leave
// the others available. The dashboard needs at most three of each kind.
pub(super) async fn dashboard(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
) -> Web {
    let music = dashboard_music(&pool, writer, &user.id)
        .await
        .unwrap_or(Value::Null);
    crate::home_media::dashboard_with_music(&pool, &user.id, Some(music)).await
}
fn image(value: &Value) -> Option<String> {
    let url = url::Url::parse(value.as_str()?).ok()?;
    (url.scheme() == "https").then(|| url.into())
}
fn dashboard_track(song: Value) -> Value {
    let artists = rows(&song["artists"])
        .iter()
        .filter_map(|a| a["name"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    json!({"id":song["id"],"name":song["name"],"url":song["url"],"imageUrl":image(&song["album"]["image"]),"artists":artists})
}
async fn dashboard_music(pool: &PgPool, writer: Writer, user: &str) -> Result<Value, ApiError> {
    let Some(cache) = Cache::load(writer, user).await? else {
        return Ok(Value::Null);
    };
    let recent = sqlx::query_as::<_, (DateTime<Utc>, String, DateTime<Utc>)>(
        "SELECT played_at,track_id,expires_at FROM public.kamille_api_music_plays
           WHERE user_id=$1 AND binding=$2 AND played_at>$3 ORDER BY played_at DESC LIMIT 12",
    )
    .bind(user)
    .bind(&cache.binding)
    .bind(Utc::now() - chrono::Duration::days(cache.days.into()))
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await
    .map_err(db)?;
    let entries = cache.fetch("lists", None, None, 0).await?;
    let top = |kind: &str| {
        rows(&entries)
            .iter()
            .filter(|r| r["kind"] == kind && r["range"] == "short_term")
            .take(9)
            .collect::<Vec<_>>()
    };
    let artists = top("artist");
    let tracks = top("track");
    let ids = recent
        .iter()
        .map(|r| r.1.as_str())
        .chain(
            artists
                .iter()
                .chain(&tracks)
                .filter_map(|r| r["id"].as_str()),
        )
        .collect::<Vec<_>>();
    let assets = cache.load_items(ids, true).await?;
    let recent = recent
        .into_iter()
        .filter_map(|(at, id, end)| {
            if end
                .timestamp_millis()
                .min(at.timestamp_millis() + cache.ttl())
                <= now()
            {
                return None;
            }
            let mut row = dashboard_track(assets.get("track", &id)?);
            row["playedAt"] = json!(at.to_rfc3339_opts(SecondsFormat::Millis, true));
            Some(row)
        })
        .take(3)
        .collect::<Vec<_>>();
    let artists=artists.into_iter().filter(|r|expiry(r)>now()).filter_map(|r|{
        let artist=assets.get("artist",r["id"].as_str()?)?;
        Some(json!({"id":artist["id"],"url":artist["url"],"name":artist["name"],"genre":artist["genre"],"imageUrl":image(&artist["image"])}))
    }).take(3).collect::<Vec<_>>();
    let tracks = tracks
        .into_iter()
        .filter(|r| expiry(r) > now())
        .filter_map(|r| assets.get("track", r["id"].as_str()?))
        .take(3)
        .map(dashboard_track)
        .collect::<Vec<_>>();
    if !cache.current().await? {
        return Ok(Value::Null);
    }
    Ok(json!({"recent":recent,"topArtists":artists,"topTracks":tracks}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plays_cursor_preserves_ties_and_legacy_time_only() {
        let stamp = "2024-02-29T23:59:59.1234567Z";
        let (date, track) = cursor(stamp).unwrap();
        assert_eq!(date.timestamp_subsec_micros(), 123000);
        assert_eq!(track, None);
        assert_eq!(cursor(&format!("{stamp}_A123")).unwrap().1, Some("A123"));
        for bad in [
            "2025-02-29T12:00:00Z",
            "2025-01-01T00:00:60Z",
            "2025-01-01T00:00:00+02:00",
            "2025-01-01T00:00:00Z_bad_id",
        ] {
            assert!(cursor(bad).is_none());
        }
    }
}
