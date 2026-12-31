use crate::{ApiError, User};
use axum::{Extension, extract::State, response::Response};
use serde_json::{Value, json};
use sqlx::PgPool;

pub(crate) async fn spotify_feed(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // readPlaylistFeed only checks whether the account is connected. A
    // background sync problem does not turn off a connected user's switches.
    let settings = crate::public::music::outbound::reads::sharing(&pool, &user.id)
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
