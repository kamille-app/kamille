//! The Music website reads only the signed-in user's active Spotify cache.
//! The worker still owns provider requests and refreshes. No raw account
//! identifiers, grant scopes or encrypted rows reach the web response.
use crate::{
    core::{
        playlists::{LIKED, liked},
        time::cursor,
    },
    outbound::{cache::Cache, reads},
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::Utc;
use kamille_platform::{contract::Repeat, database::Error, reply::ApiError, request::Writer};
use kamille_shared::{auth::User, pagination::param};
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
/// A repeat is always safe: these routes read, or set the switches to the same again.
fn failure(error: Error) -> ApiError {
    failed(error, FAILED)
}
fn failed(error: Error, message: &'static str) -> ApiError {
    ApiError::database(error, message).repeat(Repeat::Safe)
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
    let listed = cache.lists().await.map_err(failure)?;
    let read = reads::playlist(&pool, &user.id, &cache.binding, LIKED)
        .await
        .map_err(failure)?;
    let shown = &recent[..recent.len().min(100)];
    let ids = shown.iter().map(|play| play.track.as_str());
    let assets = cache
        .resources(ids.chain(listed.iter().map(|place| place.id.as_str())))
        .await
        .map_err(failure)?;
    let now = Utc::now().timestamp_millis();
    // Page by stored plays, even if one of the displayed songs lacks details.
    let next = (recent.len() > 100).then(|| recent[99].cursor());
    let plays = shown.iter().filter_map(|play| {
        let mut item = json!(play.song(&assets, cache.ttl(), now)?);
        item["playedAt"] = json!(play.played_at());
        Some(item)
    });
    let plays = plays.collect::<Vec<_>>();
    let lists = listed.iter().filter_map(|place| {
        let mut item = json!(place.item(&assets, now)?);
        item["list"] = json!(place.kind);
        item["range"] = json!(place.range);
        Some(item)
    });
    let lists = lists.collect::<Vec<_>>();
    let mut liked = json!(liked(read.as_ref(), cache.ttl(), now));
    liked["image"] = Value::Null;
    liked["needsLibraryAccess"] = json!(!cache.library);
    liked["list"] = json!("playlist");
    liked["range"] = json!("all");
    if !cache.current().await.map_err(failure)? {
        return Ok(Json(Value::Null).into_response());
    }
    Ok(Json(json!({"next":next,"plays":plays,"lists":lists,"likedSongs":liked,"days":cache.days,"insights":enabled()})).into_response())
}
