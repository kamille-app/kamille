//! The mobile connection and feed switches never need Spotify content.
//! Bun owns retention configuration and provider-specific error reporting.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDateTime;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User, activity_stats::iso, database::PREPARE, health_reads::app_origin};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/music/connection", get(connection))
        .route("/api/v1/music/feed-sharing", get(feed_sharing))
}

// The gateway supplies the normalized result of retentionDays(), never an
// inbound client header. Missing context during a rollout means local handling.
fn history_days(headers: &HeaderMap) -> Option<u8> {
    let mut values = headers.get_all("x-kamille-spotify-history-days").iter();
    let raw = values.next()?.to_str().ok()?;
    let days = raw.parse::<u8>().ok()?;
    (values.next().is_none() && (1..=183).contains(&days) && raw == days.to_string())
        .then_some(days)
}

#[derive(FromRow)]
struct Connection {
    status: String,
    last_synced_at: Option<NaiveDateTime>,
    can_read_liked_songs: bool,
    is_syncing: bool,
    can_sync_at: Option<NaiveDateTime>,
    needs_bun: bool,
}

pub(crate) async fn connection(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let Some(days) = history_days(&headers) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let row = sqlx::query_as::<_, Connection>(
        "SELECT status, last_synced_at, can_read_liked_songs, is_syncing, can_sync_at, needs_bun
           FROM public.kamille_api_music_connection WHERE user_id = $1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;

    Ok(match connection_body(row.as_ref(), days) {
        Some(body) => Json(body).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

fn connection_body(row: Option<&Connection>, days: u8) -> Option<Value> {
    if row.is_some_and(|r| r.needs_bun) {
        return None;
    }
    let (status, problem) = match row.map(|r| r.status.as_str()) {
        None => ("not_connected", None),
        Some("error") => ("needs_reconnect", Some("access_ended")),
        Some("connected") => ("connected", None),
        _ => return None,
    };
    let connected = row.filter(|_| status == "connected");
    Some(json!({
        "status": status,
        "problem": problem,
        "canReadLikedSongs": connected.is_some_and(|r| r.can_read_liked_songs),
        "lastSyncedAt": row.and_then(|r| r.last_synced_at).map(iso),
        "isSyncing": connected.is_some_and(|r| r.is_syncing),
        "canSyncAt": connected.and_then(|r| r.can_sync_at).map(iso),
        "historyDays": days,
        "webUrl": format!("{}/dashboard/integrations#spotify", app_origin()),
    }))
}

pub(crate) async fn feed_sharing(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // A sync problem does not invalidate a connected account's preferences.
    let row = sqlx::query_as::<_, (String, bool, Option<bool>)>(
        "SELECT status, shares_playlists, liked_enabled
           FROM public.kamille_api_music_connection WHERE user_id = $1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;

    let (code, message) = match row {
        Some((status, playlists, liked)) if status == "connected" => {
            return Ok(Json(sharing_body(playlists, liked)).into_response());
        }
        Some((status, _, _)) if status == "error" => (
            "spotify_reconnect",
            "Spotify has to be connected again on the website.",
        ),
        None => ("spotify_not_connected", "Spotify is not connected."),
        _ => return Ok(StatusCode::NO_CONTENT.into_response()),
    };
    Ok((
        StatusCode::CONFLICT,
        Json(json!({"error":{"code":code, "message":message}})),
    )
        .into_response())
}

fn sharing_body(playlists: bool, liked: Option<bool>) -> Value {
    json!({
        "sharesPlaylists": playlists,
        "sharesLikedSongs": liked.unwrap_or(playlists),
        "likedSongsFollowPlaylists": liked.is_none(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_requires_one_normalized_gateway_value() {
        let key = "x-kamille-spotify-history-days";
        let mut headers = HeaderMap::new();
        assert_eq!(history_days(&headers), None);
        for raw in ["0", "184", "1.2", "030", "+1", "30, 31"] {
            headers.insert(key, raw.parse().unwrap());
            assert_eq!(history_days(&headers), None);
        }
        for days in [1, 30, 183] {
            headers.insert(key, days.to_string().parse().unwrap());
            assert_eq!(history_days(&headers), Some(days));
        }
        headers.append(key, "183".parse().unwrap());
        assert_eq!(history_days(&headers), None);
    }

    #[test]
    fn reconnect_keeps_last_sync_but_hides_live_capabilities() {
        let at = "2026-01-02T03:04:05.006".parse().unwrap();
        let mut row = Connection {
            status: "error".into(),
            last_synced_at: Some(at),
            can_read_liked_songs: true,
            is_syncing: true,
            can_sync_at: Some(at),
            needs_bun: false,
        };
        let body = connection_body(Some(&row), 17).unwrap();
        assert_eq!(body["status"], "needs_reconnect");
        assert_eq!(body["problem"], "access_ended");
        assert_eq!(body["lastSyncedAt"], "2026-01-02T03:04:05.006Z");
        assert_eq!(body["canReadLikedSongs"], false);
        assert_eq!(body["isSyncing"], false);
        assert!(body["canSyncAt"].is_null());
        assert_eq!(body["historyDays"], 17);
        row.needs_bun = true;
        assert!(connection_body(Some(&row), 17).is_none());
    }

    #[test]
    fn only_an_unset_liked_songs_switch_inherits() {
        for playlists in [false, true] {
            for liked in [None, Some(false), Some(true)] {
                let body = sharing_body(playlists, liked);
                assert_eq!(body["sharesPlaylists"], playlists);
                assert_eq!(body["sharesLikedSongs"], liked.unwrap_or(playlists));
                assert_eq!(body["likedSongsFollowPlaylists"], liked.is_none());
            }
        }
    }
}
