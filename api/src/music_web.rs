//! Read only live Spotify cache metadata. The web gateway verifies the same
//! connection before resolving encrypted details. No provider requests.
use crate::{ApiError, User, database::PREPARE};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/spotify/data", get(data))
        .route("/api/integrations/spotify/insights", get(insights))
        .route("/api/integrations/spotify/playlist-search", get(search))
        .route("/api/integrations/spotify/playlists/{id}", get(playlist))
        // The gateway composes the app's answer. It never forwards these.
        .route("/api/v1/music/playlists", get(playlists))
        .route("/api/v1/music/playlists/{playlistId}", get(playlist))
}

fn failure(e: sqlx::Error) -> ApiError {
    ApiError::database(e, "Spotify request failed.")
}
fn local() -> Response {
    StatusCode::NO_CONTENT.into_response()
}
fn id_allowed(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && value.bytes().all(|b| b.is_ascii_alphanumeric())
}
#[derive(Deserialize)]
struct Window {
    days: u8,
    before: Option<i64>,
    track: Option<String>,
}

async fn data(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(window): Query<Window>,
) -> Result<Response, ApiError> {
    if !(1..=183).contains(&window.days)
        || window
            .track
            .as_deref()
            .is_some_and(|id| !id_allowed(id) || window.before.is_none())
    {
        return Ok(local());
    }
    let before = window
        .before
        .and_then(DateTime::<Utc>::from_timestamp_millis);
    if window.before.is_some() && before.is_none() {
        return Ok(local());
    }
    let since = Utc::now() - chrono::Duration::days(window.days.into());
    let mut rows = sqlx::query_as::<_, (String, DateTime<Utc>, String, DateTime<Utc>)>(
        "SELECT binding,played_at,track_id,expires_at FROM public.kamille_api_music_plays
          WHERE user_id=$1 AND played_at>$2
            AND ($3::timestamptz IS NULL OR played_at<$3 OR (played_at=$3 AND track_id<$4))
          ORDER BY played_at DESC,track_id DESC LIMIT 101",
    )
    .bind(&user.id)
    .bind(since)
    .bind(before)
    .bind(window.track)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(failure)?;
    let binding = if let Some(first) = rows.first() {
        Some(first.0.clone())
    } else {
        sqlx::query_scalar::<_, String>(
            "SELECT binding FROM public.kamille_api_music_playlists
          WHERE user_id=$1 AND playlist_id='liked-songs'",
        )
        .bind(user.id)
        .persistent(*PREPARE)
        .fetch_optional(&pool)
        .await
        .map_err(failure)?
    };
    // Do not derive the cursor from displayed songs: encrypted details may
    // expire before the play does.
    let next = if rows.len() > 100 {
        rows.truncate(100);
        rows.last().map(|(_, time, id, _)| {
            format!(
                "{}_{}",
                time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                id
            )
        })
    } else {
        None
    };
    let plays = rows
        .into_iter()
        .map(|(_, played, id, expires)| {
            json!({
                "playedAt":played.timestamp_millis(),
                "trackId":id,
                "expiresAt":expires.timestamp_millis()
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({"binding":binding,"plays":plays,"next":next})).into_response())
}

#[derive(FromRow)]
struct Playlist {
    binding: String,
    listed_until: Option<DateTime<Utc>>,
    read_until: Option<DateTime<Utc>>,
    item_count: Option<i32>,
    refused: Option<bool>,
    complete: bool,
    refreshing: bool,
    stored: i64,
}

impl Playlist {
    fn page(&self, id: &str) -> Value {
        let state = if self.refused == Some(true) {
            "refused"
        } else if self.complete || self.stored > 0 {
            "ok"
        } else {
            "pending"
        };
        json!({
            "binding": self.binding,
            "id":id,
            "state":state,
            "stored":self.stored,
            "refreshing":self.refreshing || self.item_count.is_some_and(|n| self.stored<i64::from(n)),
            "count":self.item_count,
            "listedUntil":self.listed_until.map(|t|t.timestamp_millis()),
            "readUntil":self.read_until.map(|t|t.timestamp_millis())
        })
    }
}

async fn playlist(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    if id != "liked-songs" && !id_allowed(&id) {
        return Ok(local());
    }
    let row = sqlx::query_as::<_, Playlist>(
        "SELECT binding,listed_until,read_until,item_count,refused,complete,refreshing,stored
           FROM public.kamille_api_music_playlists WHERE user_id=$1 AND playlist_id=$2",
    )
    .bind(user.id)
    .bind(&id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(failure)?;
    Ok(Json(row.map_or(json!({"binding":null}), |p| p.page(&id))).into_response())
}

#[derive(FromRow)]
struct Listed {
    playlist_id: String,
    position: Option<i32>,
    #[sqlx(flatten)]
    row: Playlist,
}

fn listing(rows: &[Listed]) -> Option<Value> {
    // Bun keeps the library order. It decides between two equal positions.
    if rows.len() > 10000
        || rows
            .windows(2)
            .any(|pair| pair[0].position == pair[1].position)
    {
        return None;
    }
    let playlists = rows
        .iter()
        .map(|listed| {
            let mut page = listed.row.page(&listed.playlist_id);
            page.as_object_mut()?.remove("binding")?;
            Some(page)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(json!({"binding":rows.first().map(|r| &r.row.binding),"playlists":playlists}))
}

/// Liked Songs, then the listed playlists. Names and the search stay in Bun.
async fn playlists(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let rows = sqlx::query_as::<_, Listed>(
        "SELECT playlist_id,position,binding,listed_until,read_until,item_count,refused,complete,refreshing,stored
           FROM public.kamille_api_music_playlists WHERE user_id=$1
          ORDER BY position NULLS FIRST LIMIT 10001",
    )
    .bind(user.id)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(failure)?;
    Ok(listing(&rows).map_or_else(local, |body| Json(body).into_response()))
}

async fn search(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // Do not transmit the query. Only listed, searchable playlists need to
    // have their tracks decrypted, in library order with Liked Songs first.
    type Entry = (String, String, i64, Option<i32>, Option<DateTime<Utc>>);
    let rows=sqlx::query_as::<_,Entry>(
        "SELECT binding,playlist_id,stored,position,listed_until FROM public.kamille_api_music_playlists
          WHERE user_id=$1 AND (playlist_id='liked-songs' OR stored>0)
          ORDER BY position NULLS FIRST LIMIT 10001")
        .bind(user.id).persistent(*PREPARE).fetch_all(&pool).await.map_err(failure)?;
    if rows.len() > 10000 || rows.windows(2).any(|pair| pair[0].3 == pair[1].3) {
        return Ok(local());
    }
    let binding = rows.first().map(|r| &r.0);
    let until = rows
        .iter()
        .filter_map(|r| r.4)
        .min()
        .map(|t| t.timestamp_millis());
    let ids = rows
        .iter()
        .filter(|r| r.2 > 0)
        .map(|r| &r.1)
        .collect::<Vec<_>>();
    Ok(Json(json!({"binding":binding,"ids":ids,"until":until})).into_response())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusal_wins_over_stored_tracks_and_in_progress_is_independent() {
        let mut row = Playlist {
            binding: "key".into(),
            listed_until: None,
            read_until: None,
            item_count: Some(3),
            refused: Some(true),
            complete: false,
            refreshing: false,
            stored: 2,
        };
        let page = row.page("Mix");
        assert_eq!(page["state"], "refused");
        assert_eq!(page["refreshing"], true);
        row.refused = None;
        assert_eq!(row.page("Mix")["state"], "ok");
        row.stored = 0;
        assert_eq!(row.page("Mix")["state"], "pending");
        row.item_count = Some(0);
        row.complete = true;
        assert_eq!(row.page("Mix")["state"], "ok");
        assert_eq!(row.page("Mix")["refreshing"], false);
    }

    #[test]
    fn a_listing_names_its_binding_once_and_leaves_equal_positions_to_bun() {
        let listed = |id: &str, position| Listed {
            playlist_id: id.into(),
            position,
            row: Playlist {
                binding: "key".into(),
                listed_until: None,
                read_until: None,
                item_count: None,
                refused: None,
                complete: false,
                refreshing: false,
                stored: 0,
            },
        };
        let mut rows = vec![
            listed("liked-songs", None),
            listed("Mix", Some(0)),
            listed("Other", Some(4)),
        ];
        let body = listing(&rows).unwrap();
        assert_eq!(body["binding"], "key");
        assert_eq!(body["playlists"][2]["id"], "Other");
        assert!(body["playlists"][0].get("binding").is_none());
        rows[2].position = Some(0);
        assert!(listing(&rows).is_none());
        assert_eq!(listing(&[]).unwrap()["binding"], Value::Null);
    }
}
