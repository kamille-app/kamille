//! Web shelves, episodes and diary. Direct requests can enqueue catalogue refreshes.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{ApiError, User, database::PREPARE, nutrition::js_trim, pagination::param, parse_uuid};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/watching/diary", get(diary))
        .route("/api/watching/entries", get(entries))
        .route("/api/watching/entries/{id}", get(entry))
        .route("/api/watching/entries/{id}/episodes", get(episodes))
}

fn database(error: sqlx::Error) -> ApiError {
    ApiError::database(error, "Failed to load watching records")
}

fn invalid(fields: Value, forms: &[&str]) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({
            "error":"Invalid request payload",
            "details":{"fieldErrors": fields, "formErrors": forms}
        })),
    )
        .into_response()
}

fn missing() -> ApiError {
    ApiError::not_found("Entry not found")
}

fn defer() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Clone)]
pub(crate) struct Direct(pub PgPool);

impl Direct {
    pub(crate) async fn schedule(
        &self,
        user: &str,
        action: &str,
        data: Value,
    ) -> Result<(), ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT public.kamille_api_media_job($1,$2,$3,$4)")
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(action)
            .bind(data)
            .persistent(*PREPARE)
            .fetch_one(&self.0)
            .await
            .map_err(database)?;
        Ok(())
    }
}

async fn images_for(
    pool: &PgPool,
    user: &str,
    direct: Option<&Extension<Direct>>,
) -> Result<Option<Images>, ApiError> {
    let images = Images::load(pool).await?;
    let Some(Extension(writer)) = direct.filter(|_| images.is_none()) else {
        return Ok(images);
    };
    writer.schedule(user, "refresh-images", json!({})).await?;
    let stale=sqlx::query_as("SELECT secure_base_url,poster_sizes,backdrop_sizes FROM tmdb_configuration WHERE id='images'")
        .persistent(*PREPARE).fetch_optional(pool).await.map_err(database)?;
    Ok(Some(stale.unwrap_or_else(|| Images {
        secure_base_url: "https://image.tmdb.org/t/p/".into(),
        poster_sizes: sqlx::types::Json(vec!["w342".into()]),
        backdrop_sizes: sqlx::types::Json(vec!["w780".into()]),
    })))
}

#[derive(FromRow)]
pub(crate) struct Images {
    secure_base_url: String,
    poster_sizes: sqlx::types::Json<Vec<String>>,
    backdrop_sizes: sqlx::types::Json<Vec<String>>,
}

impl Images {
    #[cfg(feature = "native-auth")]
    pub(crate) async fn for_catalogue(pool: &PgPool) -> Result<Self, ApiError> {
        let images = sqlx::query_as(
            "SELECT secure_base_url,poster_sizes,backdrop_sizes FROM tmdb_configuration
          WHERE id='images' AND fetched_at>(now() AT TIME ZONE 'UTC') - interval '180 days'",
        )
        .persistent(*PREPARE)
        .fetch_optional(pool)
        .await
        .map_err(database)?;
        Ok(images.unwrap_or_else(|| Self {
            secure_base_url: "https://image.tmdb.org/t/p/".into(),
            poster_sizes: sqlx::types::Json(vec![]),
            backdrop_sizes: sqlx::types::Json(vec![]),
        }))
    }

    pub(crate) async fn load(pool: &PgPool) -> Result<Option<Self>, ApiError> {
        sqlx::query_as(
            "SELECT secure_base_url, poster_sizes, backdrop_sizes FROM tmdb_configuration
              WHERE id='images' AND fetched_at >= (now() AT TIME ZONE 'UTC') - interval '30 days'",
        )
        .persistent(*PREPARE)
        .fetch_optional(pool)
        .await
        .map_err(database)
    }

    fn url(&self, path: &Value, backdrop: bool) -> Option<String> {
        let path = path.as_str().filter(|path| !path.is_empty())?;
        let (sizes, preference) = if backdrop {
            (&self.backdrop_sizes, ["w780", "w1280", "original"])
        } else {
            (&self.poster_sizes, ["w342", "w185", "original"])
        };
        let size = preference
            .into_iter()
            .find(|s| sizes.iter().any(|v| v == s))
            .or_else(|| sizes.last().map(String::as_str))
            .unwrap_or(preference[0]);
        let base = &self.secure_base_url;
        let separator = if base.ends_with('/') { "" } else { "/" };
        let slash = if path.starts_with('/') { "" } else { "/" };
        Some(format!("{base}{separator}{size}{slash}{path}"))
    }

    pub(crate) fn present(&self, mut title: Value) -> Value {
        title["posterUrl"] = json!(self.url(&title["posterPath"], false));
        title["backdropUrl"] = json!(self.url(&title["backdropPath"], true));
        let credits = title
            .as_object_mut()
            .unwrap()
            .remove("credits")
            .unwrap_or_default();
        let names: Vec<_> = credits
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|credit| credit["name"].as_str())
            .map(js_trim)
            .filter(|s| !s.is_empty())
            .collect();
        title["director"] = json!((!names.is_empty()).then(|| names.join(", ")));
        title
    }
}

pub(crate) const SUMMARY: &str = "jsonb_build_object(
    'id',t.id, 'kind',t.kind, 'tmdbId',t.tmdb_id, 'imdbId',t.imdb_id, 'title',t.title,
    'originalTitle',t.original_title, 'year',t.year, 'releaseDate',t.release_date,
    'overview',t.overview, 'posterPath',t.poster_path, 'backdropPath',t.backdrop_path,
    'credits',t.credits, 'runtimeMinutes',t.runtime_minutes, 'genres',coalesce(t.genres,'[]'),
    'detailFetched',t.detail_fetched_at IS NOT NULL, 'detailsExpired',t.blanked_at IS NOT NULL)";

fn date(value: &str) -> Option<NaiveDate> {
    let parsed = value.parse::<NaiveDate>().ok()?;
    (value.len() == 10 && value >= "0100-01-01" && parsed.to_string() == value).then_some(parsed)
}

async fn diary(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    direct: Option<Extension<Direct>>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut fields = json!({});
    let [from, to] = ["from", "to"].map(|key| {
        let raw = param(&params, key).filter(|s| !s.is_empty())?;
        let result = date(raw);
        if result.is_none() {
            fields[key] = json!(["must be a YYYY-MM-DD date"]);
        }
        result
    });
    if fields != json!({}) {
        return Ok(invalid(fields, &[]));
    }
    if from.zip(to).is_some_and(|(f, t)| f > t) {
        return Ok(invalid(fields, &["from must be on or before to"]));
    }
    let Some(images) = images_for(&pool, &user.id, direct.as_ref()).await? else {
        return Ok(defer());
    };
    let logs = logs(&pool, &user.id, &images, from, to, None).await?;
    Ok(Json(json!({"logs":logs})).into_response())
}

#[cfg(feature = "native-auth")]
pub(crate) async fn one_log(
    pool: &PgPool,
    user: &str,
    writer: &Extension<Direct>,
    id: Uuid,
) -> Result<Value, ApiError> {
    let images = images_for(pool, user, Some(writer))
        .await?
        .ok_or_else(missing)?;
    logs(pool, user, &images, None, None, Some(id))
        .await?
        .pop()
        .ok_or_else(|| ApiError::not_found("Log not found"))
}

async fn logs(
    pool: &PgPool,
    user: &str,
    images: &Images,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    id: Option<Uuid>,
) -> Result<Vec<Value>, ApiError> {
    let query = format!(
        r#"SELECT jsonb_build_object(
            'id',l.id,'entryId',l.entry_id,'watchedOn',l.watched_on,
            'loggedAt',to_char(l.logged_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
            'rating',l.rating,'rewatch',l.rewatch,'review',l.review,'tags',l.tags,
            'importSource',l.import_source,'externalId',l.external_id,'target',l.log_target,
            'seasonNumber',l.season_number,'version',l.version), {SUMMARY}
        FROM watch_logs l
        JOIN watch_entries e ON e.id=l.entry_id AND e.user_id=l.user_id
        JOIN screen_titles t ON t.id=e.title_id
        WHERE l.user_id=$1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL
          AND ($2::date IS NULL OR l.watched_on >= $2)
          AND ($3::date IS NULL OR l.watched_on <= $3)
          AND ($4::uuid IS NULL OR l.id=$4)
        ORDER BY l.watched_on DESC NULLS LAST,l.logged_at DESC,l.created_at DESC"#
    );
    let rows: Vec<(Value, Value)> = sqlx::query_as(&query)
        .bind(user)
        .bind(from)
        .bind(to)
        .bind(id)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(database)?;
    let logs: Vec<_> = rows
        .into_iter()
        .map(|(mut log, title)| {
            log["title"] = images.present(title);
            log
        })
        .collect();
    Ok(logs)
}

async fn entries(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    direct: Option<Extension<Direct>>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let kind = param(&params, "kind").filter(|s| !s.is_empty());
    let status = param(&params, "status").filter(|s| !s.is_empty());
    let mut fields = json!({});
    if kind.is_some_and(|s| !matches!(s, "tv" | "movie")) {
        fields["kind"] = json!([r#"must be "movie" or "tv""#]);
    }
    if status.is_some_and(|s| {
        !matches!(
            s,
            "watched" | "watchlist" | "watching" | "finished" | "paused" | "dropped"
        )
    }) {
        fields["status"] = json!([
            r#"must be "dropped", "finished", "paused", "watched", "watching" or "watchlist""#
        ]);
    }
    if fields != json!({}) {
        return Ok(invalid(fields, &[]));
    }
    shelf(&pool, &user.id, None, kind, status, false, direct.as_ref()).await
}

async fn entry(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    direct: Option<Extension<Direct>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    shelf(
        &pool,
        &user.id,
        Some(parse_uuid(&id).ok_or_else(missing)?),
        None,
        None,
        false,
        direct.as_ref(),
    )
    .await
}

async fn episodes(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    direct: Option<Extension<Direct>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    shelf(
        &pool,
        &user.id,
        Some(parse_uuid(&id).ok_or_else(missing)?),
        None,
        None,
        true,
        direct.as_ref(),
    )
    .await
}

#[derive(FromRow)]
struct ShelfRow {
    id: Uuid,
    entry: Value,
    summary: Value,
    tv: bool,
    ended: bool,
    refresh: bool,
}

pub(crate) async fn shelf(
    pool: &PgPool,
    user: &str,
    id: Option<Uuid>,
    kind: Option<&str>,
    status: Option<&str>,
    episode_list: bool,
    direct: Option<&Extension<Direct>>,
) -> Result<Response, ApiError> {
    shelf_page(pool, user, id, (kind, status), episode_list, direct, None).await
}

// Bound connector queries before expanding season and episode progress.
pub(crate) async fn shelf_page(
    pool: &PgPool,
    user: &str,
    id: Option<Uuid>,
    (kind, status): (Option<&str>, Option<&str>),
    episode_list: bool,
    direct: Option<&Extension<Direct>>,
    limit: Option<i64>,
) -> Result<Response, ApiError> {
    // A series with missing seasons, incomplete episode lists or a stale
    // current season must still pass through the catalogue refresh logic.
    let query = format!(
        "SELECT e.id, {SUMMARY} AS summary, e.kind='tv' AS tv,
        coalesce(t.tv_status IN ('Ended','Canceled'),false) AS ended,
        (e.kind='tv' AND (t.detail_fetched_at IS NULL OR t.fetched_at < deadline
            OR NOT EXISTS (SELECT 1 FROM screen_seasons WHERE title_id=t.id)
            OR EXISTS (SELECT 1 FROM screen_seasons WHERE title_id=t.id AND episodes_fetched_at IS NULL)
            OR coalesce((SELECT episodes_fetched_at < deadline FROM screen_seasons
                         WHERE title_id=t.id AND season_number>0 ORDER BY season_number DESC LIMIT 1),false)
        )) AS refresh,
        jsonb_build_object('id',e.id,'kind',e.kind,'status',e.status,'rating',e.rating,
            'liked',e.liked,'favouritePosition',e.favourite_position,'visibility',e.visibility,
            'importSource',e.import_source,'version',e.version,
            'logCount',logs.total,'lastWatchedOn',logs.last_date,
            'progress',null,'nextEpisode',null,'upcomingEpisode',null,
            'seasonRatings',coalesce((SELECT jsonb_agg(jsonb_build_object(
                'seasonNumber',season_number,'rating',rating,'version',version) ORDER BY season_number)
                FROM watch_season_ratings WHERE entry_id=e.id AND user_id=$1 AND deleted_at IS NULL),'[]')
        ) AS entry
        FROM watch_entries e JOIN screen_titles t ON t.id=e.title_id
        CROSS JOIN LATERAL (SELECT (now() AT TIME ZONE 'UTC') -
            CASE WHEN t.tv_status IN ('Returning Series','In Production')
              THEN interval '1 day' ELSE interval '30 days' END AS deadline) age
        CROSS JOIN LATERAL (SELECT count(*) AS total,max(watched_on) AS last_date
            FROM watch_logs WHERE entry_id=e.id AND user_id=$1 AND deleted_at IS NULL) logs
        WHERE e.user_id=$1 AND e.deleted_at IS NULL
          AND ($2::uuid IS NULL OR e.id=$2) AND ($3::text IS NULL OR e.kind=$3)
          AND ($4::text IS NULL OR e.status=$4)
        ORDER BY e.updated_at DESC LIMIT $5"
    );
    let rows: Vec<ShelfRow> = sqlx::query_as(&query)
        .bind(user)
        .bind(id)
        .bind(kind)
        .bind(status)
        .bind(limit)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(database)?;
    if rows.is_empty() {
        if id.is_some() {
            return Err(missing());
        }
        return Ok(Json(json!({"entries":[]})).into_response());
    }
    if episode_list && !rows[0].tv {
        return Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Episode progress is only for shows",
        ));
    }
    if rows.iter().any(|row| row.refresh) {
        let Some(Extension(writer)) = direct else {
            return Ok(defer());
        };
        let ids = rows
            .iter()
            .filter(|row| row.refresh)
            .map(|row| &row.summary["id"])
            .collect::<Vec<_>>();
        for chunk in ids.chunks(100) {
            writer
                .schedule(user, "refresh-shows", json!({"titleIds":chunk}))
                .await?;
        }
    }
    let Some(images) = images_for(pool, user, direct).await? else {
        return Ok(defer());
    };
    let shows: Vec<_> = rows.iter().filter(|row| row.tv).map(|row| row.id).collect();
    let mut by_entry = BTreeMap::<Uuid, Vec<Episode>>::new();
    if !shows.is_empty() {
        let episodes = sqlx::query_as::<_, Episode>(
            "SELECT e.id AS entry_id,ep.id,ep.season_id,ep.season_number,ep.episode_number,
            ep.tmdb_id,ep.name,ep.air_date,ep.runtime_minutes,p.episode_id IS NOT NULL AS watched,p.watched_on
            FROM watch_entries e JOIN screen_episodes ep ON ep.title_id=e.title_id
            LEFT JOIN watch_episode_plays p ON p.entry_id=e.id AND p.episode_id=ep.id
                AND p.user_id=$1 AND p.deleted_at IS NULL
            WHERE e.user_id=$1 AND e.id=ANY($2) AND e.deleted_at IS NULL
            ORDER BY ep.season_number,ep.episode_number",
        )
            .bind(user).bind(&shows).persistent(*PREPARE).fetch_all(pool).await.map_err(database)?;
        for episode in episodes {
            by_entry.entry(episode.entry_id).or_default().push(episode);
        }
    }
    let today = Utc::now().date_naive();
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let mut entry = row.entry;
        if row.tv {
            let episodes = by_entry.remove(&row.id).unwrap_or_default();
            let last = last_aired(&episodes, today);
            if episode_list {
                return seasons(pool, user, row.id, &images, &episodes, |ep| {
                    ep.aired(today, row.ended, last)
                })
                .await;
            }
            progress(&mut entry, &episodes, today, row.ended, last);
        }
        entry["title"] = images.present(row.summary);
        if id.is_some() {
            return Ok(Json(json!({"entry":entry})).into_response());
        }
        entries.push(entry);
    }
    Ok(Json(json!({"entries":entries})).into_response())
}

#[derive(FromRow)]
struct Episode {
    entry_id: Uuid,
    id: Uuid,
    season_id: Uuid,
    season_number: i32,
    episode_number: i32,
    tmdb_id: Option<i32>,
    name: Option<String>,
    air_date: Option<NaiveDate>,
    runtime_minutes: Option<i32>,
    watched: bool,
    watched_on: Option<NaiveDate>,
}

type Position = (i32, i32);

impl Episode {
    fn position(&self) -> Position {
        (self.season_number, self.episode_number)
    }
    fn aired(&self, today: NaiveDate, ended: bool, last: Option<Position>) -> bool {
        self.air_date.map_or_else(
            || ended || last.is_some_and(|pos| pos > self.position()),
            |d| d <= today,
        )
    }
}

fn last_aired(episodes: &[Episode], today: NaiveDate) -> Option<Position> {
    episodes
        .iter()
        .rev()
        .find(|ep| ep.season_number > 0 && ep.air_date.is_some_and(|day| day <= today))
        .map(Episode::position)
}

fn progress(
    entry: &mut Value,
    episodes: &[Episode],
    today: NaiveDate,
    ended: bool,
    last: Option<Position>,
) {
    let mut counts = BTreeMap::<i32, (usize, usize)>::new();
    let mut total = 0;
    let mut watched = 0;
    for ep in episodes.iter().filter(|ep| ep.season_number > 0) {
        let (seen, aired) = counts.entry(ep.season_number).or_default();
        if ep.aired(today, ended, last) {
            *aired += 1;
            total += 1;
            if ep.watched {
                *seen += 1;
                watched += 1;
            } else if entry["nextEpisode"].is_null() {
                entry["nextEpisode"] = json!({
                    "id": ep.id, "seasonNumber": ep.season_number,
                    "episodeNumber": ep.episode_number, "name": ep.name, "airDate": ep.air_date
                });
            }
        } else if ep.air_date.is_some() && entry["upcomingEpisode"].is_null() {
            entry["upcomingEpisode"] = json!({
                "seasonNumber": ep.season_number,
                "episodeNumber": ep.episode_number, "airDate": ep.air_date
            });
        }
    }
    let seasons: Vec<_> = counts
        .into_iter()
        .map(|(n, (seen, aired))| json!({"seasonNumber":n,"watched":seen,"aired":aired}))
        .collect();
    entry["progress"] = json!({"watched":watched,"aired":total,"seasons":seasons});
}

async fn seasons(
    pool: &PgPool,
    user: &str,
    id: Uuid,
    images: &Images,
    episodes: &[Episode],
    aired: impl Fn(&Episode) -> bool,
) -> Result<Response, ApiError> {
    let rows: Vec<(Uuid, Value)> = sqlx::query_as(
        "SELECT s.id,jsonb_build_object(
             'id',s.id,'tmdbId',s.tmdb_id,'seasonNumber',s.season_number,'name',s.name,
             'airDate',s.air_date,'episodeCount',s.episode_count,'posterPath',s.poster_path,
             'rating',r.rating,'ratingVersion',r.version)
          FROM watch_entries e JOIN screen_seasons s ON e.title_id=s.title_id
          LEFT JOIN watch_season_ratings r ON r.entry_id=e.id AND r.season_number=s.season_number
              AND r.user_id=$1 AND r.deleted_at IS NULL
          WHERE e.user_id=$1 AND e.id=$2 AND e.deleted_at IS NULL
          ORDER BY s.season_number",
    )
    .bind(user)
    .bind(id)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await
    .map_err(database)?;
    let mut by_season = BTreeMap::<Uuid, Vec<Value>>::new();
    for ep in episodes {
        by_season.entry(ep.season_id).or_default().push(json!({
          "id":ep.id,"tmdbId":ep.tmdb_id,"episodeNumber":ep.episode_number,"name":ep.name,
          "airDate":ep.air_date,"runtimeMinutes":ep.runtime_minutes,"watched":ep.watched,
          "watchedOn":ep.watched_on,"aired":aired(ep)
        }));
    }
    let seasons: Vec<_> = rows
        .into_iter()
        .map(|(id, mut row)| {
            row["posterUrl"] = json!(images.url(&row["posterPath"], false));
            row["episodes"] = Value::Array(by_season.remove(&id).unwrap_or_default());
            row
        })
        .collect();
    Ok(Json(json!({"seasons":seasons})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diary_uses_canonical_calendar_dates() {
        assert!(date("2024-02-29").is_some());
        assert!(date("0100-01-01").is_some());
        for bad in ["0099-12-31", "2025-02-29", "2025-2-01", "+2026-01-01"] {
            assert_eq!(date(bad), None);
        }
    }

    #[test]
    fn missing_air_dates_need_a_later_airing_or_an_ended_show() {
        let today = date("2026-04-05").unwrap();
        let episode = |season_number, episode_number, air_date, watched| Episode {
            entry_id: Uuid::nil(),
            id: Uuid::nil(),
            season_id: Uuid::nil(),
            season_number,
            episode_number,
            air_date,
            watched,
            name: None,
            tmdb_id: None,
            runtime_minutes: None,
            watched_on: None,
        };
        let episodes = [
            episode(0, 1, Some(today), true),
            episode(1, 1, None, true),
            episode(1, 2, Some(today), false),
            episode(2, 1, None, false),
            episode(2, 2, today.succ_opt(), false),
        ];
        let last = last_aired(&episodes, today);
        assert_eq!(last, Some((1, 2)));
        assert!(episodes[3].aired(today, true, last));
        assert!(!episodes[4].aired(today, true, last));
        let mut entry = json!({});
        progress(&mut entry, &episodes, today, false, last);
        assert_eq!(entry["progress"]["watched"], 1);
        assert_eq!(entry["progress"]["aired"], 2);
        assert_eq!(entry["progress"]["seasons"][1]["aired"], 0);
        assert_eq!(entry["nextEpisode"]["episodeNumber"], 2);
        assert_eq!(entry["upcomingEpisode"]["seasonNumber"], 2);
    }
}
