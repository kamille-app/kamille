//! Which songs are on most of a person's own playlists.
use super::Error;
use kamille_platform::database::PREPARE;
use serde_json::Value;
use sqlx::PgPool;

/// The caller checks that the connection is still the same before it reads the
/// encrypted details. This is SQL because of its aggregates.
pub(crate) async fn owned(pool: &PgPool, user: &str) -> Result<Value, Error> {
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
    Ok(sqlx::query_scalar(sql)
        .bind(user)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await?)
}
