use crate::{ApiError, User, database::PREPARE};
use axum::{Extension, extract::State, response::Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub async fn spotify_feed(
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

// The mobile receipt covers both switches. Only the first command claims it,
// and a replay must never reapply the second change.
pub async fn change_feed(
    pool: &PgPool,
    user: &str,
    playlists: Option<bool>,
    liked: Option<bool>,
    mut receipt: Option<(Uuid, String)>,
) -> Result<Option<bool>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    for (kind, enabled) in [("playlist", playlists), ("liked", liked)] {
        let Some(enabled) = enabled else { continue };
        let reply: Value = if let Some((key, hash)) = receipt.take() {
            let command = if enabled {
                kind.to_owned()
            } else {
                format!("{kind}-off")
            };
            sqlx::query_scalar("SELECT public.kamille_api_mobile_music_sharing($1,$2,$3,$4,$5)")
                .bind(user)
                .bind(Uuid::new_v4())
                .bind(command)
                .bind(key)
                .bind(hash)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await?
        } else {
            sqlx::query_scalar("SELECT public.kamille_api_write_integration_switch($1,$2,$3,$4)")
                .bind(user)
                .bind(Uuid::new_v4())
                .bind(kind)
                .bind(enabled)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await?
        };
        if reply["replayed"] == true {
            tx.commit().await?;
            return Ok(Some(true));
        }
        if reply.get("code").is_some() {
            tx.rollback().await?;
            return Ok(None);
        }
    }
    tx.commit().await?;
    Ok(Some(false))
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
