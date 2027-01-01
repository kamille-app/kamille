//! The Music website reads only the signed-in user's active Spotify cache.
//! The worker still owns provider requests and refreshes. No raw account
//! identifiers, grant scopes or encrypted rows reach the web response.
use crate::{
    core::{
        listening::{dashboard_track, image},
        playlists::{LIKED, liked},
        time::{cursor, expiry, now},
    },
    outbound::{Error, cache::Cache, reads},
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{SecondsFormat, Utc};
use kamille_platform::{reply::ApiError, request::Writer};
use kamille_shared::{auth::User, json::rows, pagination::param};
use serde_json::{Value, json};
use sqlx::PgPool;

mod feed;
mod insights;
mod playlists;

const FAILED: &str = "Spotify request failed.";
type Params = Vec<(String, String)>;
type Web = Result<Response, ApiError>;

pub fn web_routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/integrations/spotify/feed",
            get(feed::read).post(feed::change),
        )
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
fn failure(error: Error) -> ApiError {
    match error {
        Error::Database(error) => ApiError::database(error, FAILED),
        Error::Unusable => ApiError::Web(StatusCode::INTERNAL_SERVER_ERROR, FAILED),
    }
}
/// The cache of a connected account.
async fn open(writer: Writer, user: &str) -> Result<Option<Cache>, ApiError> {
    let pool = writer
        .0
        .ok_or(ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, FAILED))?;
    Cache::load(pool, user).await.map_err(failure)
}
fn enabled() -> bool {
    std::env::var("SPOTIFY_INSIGHTS").as_deref() != Ok("off")
}
async fn data(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Web {
    let before = match param(&params, "before") {
        Some(raw) => {
            Some(cursor(raw).ok_or(ApiError::Web(StatusCode::BAD_REQUEST, "Invalid date"))?)
        }
        None => None,
    };
    let Some(cache) = open(writer, &user.id).await? else {
        return Ok(Json(Value::Null).into_response());
    };
    let since = Utc::now() - chrono::Duration::days(cache.days.into());
    let recent = reads::plays(&pool, &user.id, &cache.binding, since, before, 101)
        .await
        .map_err(failure)?;
    let entries = cache.fetch("lists", None, None, 0).await.map_err(failure)?;
    let read = reads::playlist(&pool, &user.id, &cache.binding, LIKED)
        .await
        .map_err(failure)?;
    let assets = cache
        .resources(
            recent
                .iter()
                .take(100)
                .map(|r| r.1.as_str())
                .chain(rows(&entries).iter().filter_map(|r| r["id"].as_str())),
        )
        .await
        .map_err(failure)?;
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
    let mut liked = liked(&read, cache.ttl());
    liked["needsLibraryAccess"] = json!(!cache.library);
    liked["list"] = json!("playlist");
    liked["range"] = json!("all");
    if !cache.current().await.map_err(failure)? {
        return Ok(Json(Value::Null).into_response());
    }
    Ok(Json(json!({"next":next,"plays":plays,"lists":lists,"likedSongs":liked,"days":cache.days,"insights":enabled()})).into_response())
}
/// The music of the dashboard, or null without a connection.
pub async fn dashboard_music(pool: &PgPool, writer: Writer, user: &str) -> Result<Value, ApiError> {
    let Some(cache) = open(writer, user).await? else {
        return Ok(Value::Null);
    };
    let since = Utc::now() - chrono::Duration::days(cache.days.into());
    let recent = reads::plays(pool, user, &cache.binding, since, None, 12)
        .await
        .map_err(failure)?;
    let entries = cache.fetch("lists", None, None, 0).await.map_err(failure)?;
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
    let assets = cache.load_items(ids, true).await.map_err(failure)?;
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
    if !cache.current().await.map_err(failure)? {
        return Ok(Value::Null);
    }
    Ok(json!({"recent":recent,"topArtists":artists,"topTracks":tracks}))
}
