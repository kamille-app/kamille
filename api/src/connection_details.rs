use crate::{ApiError, User, database::PREPARE};
use axum::{Extension, Router, extract::State, response::Response, routing::get};
use serde_json::{Value, json};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/integrations/spotify/feed", get(spotify_feed))
}

pub(crate) async fn spotify_feed(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // readPlaylistFeed only checks whether the account is connected. A
    // background sync problem does not turn off a connected user's switches.
    let settings = sqlx::query_as::<_, (bool, Option<bool>)>(
        "SELECT shares_playlists, liked_enabled FROM public.kamille_api_music_connection
          WHERE user_id = $1 AND status = 'connected'",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|error| ApiError::database(error, "Spotify request failed."))?;
    Ok(crate::web_json(feed_body(settings)))
}

fn feed_body(settings: Option<(bool, Option<bool>)>) -> Value {
    let (playlists, liked) = settings.unwrap_or_default();
    json!({
        "connected": settings.is_some(),
        "enabled": playlists,
        "likedSongs": {
            "enabled": liked.unwrap_or(playlists),
            "followsPlaylists": liked.is_none()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_account_and_inherited_or_explicit_song_switches() {
        assert_eq!(
            feed_body(None),
            json!({
                "connected": false, "enabled": false,
                "likedSongs": {"enabled": false, "followsPlaylists": true}
            })
        );
        for playlists in [false, true] {
            for liked in [None, Some(false), Some(true)] {
                let body = feed_body(Some((playlists, liked)));
                assert_eq!(body["connected"], true);
                assert_eq!(body["enabled"], playlists);
                assert_eq!(body["likedSongs"]["enabled"], liked.unwrap_or(playlists));
                assert_eq!(body["likedSongs"]["followsPlaylists"], liked.is_none());
            }
        }
    }
}
