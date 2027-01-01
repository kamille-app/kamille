//! Turning what the feed shows on and off.
use super::Error;
use kamille_platform::database::PREPARE;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) enum Change {
    Saved,
    /// The same request was saved before. Nothing changed now.
    Replayed,
    NotConnected,
    /// The key of the request belongs to another one.
    KeyReused,
}

// The mobile receipt covers both switches. Only the first command claims it,
// and a replay must never reapply the second change.
pub(crate) async fn change_feed(
    pool: &PgPool,
    user: &str,
    playlists: Option<bool>,
    liked: Option<bool>,
    mut receipt: Option<(Uuid, String)>,
) -> Result<Change, Error> {
    let mut tx = pool.begin().await?;
    for (kind, enabled) in [("playlist", playlists), ("liked", liked)] {
        let Some(enabled) = enabled else { continue };
        let reply: Value = if let Some((key, hash)) = receipt.take() {
            let command = if enabled {
                kind.to_owned()
            } else {
                format!("{kind}-off")
            };
            let saved = sqlx::query_scalar(
                "SELECT public.kamille_api_mobile_music_sharing($1,$2,$3,$4,$5)",
            )
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(command)
            .bind(key)
            .bind(hash)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
            match saved {
                Err(e)
                    if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("K0002") =>
                {
                    return Ok(Change::KeyReused);
                }
                saved => saved?,
            }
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
            return Ok(Change::Replayed);
        }
        if reply.get("code").is_some() {
            tx.rollback().await?;
            return Ok(Change::NotConnected);
        }
    }
    tx.commit().await?;
    Ok(Change::Saved)
}
