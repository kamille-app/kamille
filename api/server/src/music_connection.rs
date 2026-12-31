//! The mobile connection and feed switches never need Spotify content.
//! Bun owns retention configuration and provider-specific error reporting.
use axum::{
    Extension, Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{ApiError, User, database::PREPARE};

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
