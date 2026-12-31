//! Read only live Spotify cache metadata. The web gateway verifies the same
//! connection before resolving encrypted details. No provider requests.
use crate::{ApiError, User, database::PREPARE};
use axum::{Extension, Json, extract::State};
use serde_json::Value;
use sqlx::PgPool;

fn failure(e: sqlx::Error) -> ApiError {
    ApiError::database(e, "Spotify request failed.")
}

pub(crate) async fn insights(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    // One snapshot for both totals and membership. Keep fifty candidates:
    // only the first ten with unexpired album and song details are rendered.
    let sql =
        "WITH own AS MATERIALIZED (
           SELECT binding,playlist_id,counted,song_id,added_at,expires_at
             FROM public.kamille_api_music_owned WHERE user_id=$1
         ), ranked AS (
           SELECT song_id,count(DISTINCT playlist_id) AS n,max(added_at) AS last_added,
                  min(expires_at) AS expiry,array_agg(DISTINCT playlist_id) AS held
             FROM own WHERE song_id IS NOT NULL
            GROUP BY song_id HAVING count(DISTINCT playlist_id)>1
            ORDER BY n DESC,last_added DESC NULLS LAST,song_id LIMIT 50
         )
         SELECT jsonb_build_object(
           'binding',(SELECT binding FROM public.kamille_api_music_playlists WHERE user_id=$1 AND playlist_id='liked-songs'),
           'ownPlaylists',count(DISTINCT playlist_id),
           'countedPlaylists',count(DISTINCT playlist_id) FILTER(WHERE counted),
           'songs',coalesce((SELECT jsonb_agg(jsonb_build_object(
             'id',song_id,'count',n,'playlists',held,'expiresAt',floor(extract(epoch FROM expiry)*1000))
             ORDER BY n DESC,last_added DESC NULLS LAST,song_id) FROM ranked),'[]'::jsonb)
         ) FROM own";
    let value = sqlx::query_scalar::<_, Value>(sql)
        .bind(user.id)
        .persistent(*PREPARE)
        .fetch_one(&pool)
        .await
        .map_err(failure)?;
    Ok(Json(value))
}
