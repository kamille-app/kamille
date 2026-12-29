//! Stored catalog reads only. A missing detail, queued refresh or episode
//! fetch belongs to Bun, including refreshes initiated by presenting a shelf.
use std::{collections::HashMap, sync::LazyLock};

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{Duration, NaiveDate, NaiveDateTime, Utc};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    book_details::picture_id,
    mobile::not_found,
    pagination::{invalid, is_timestamp, param},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/watching/titles", get(titles))
        .route("/api/v1/watching/titles/{id}", get(detail))
        .route(
            "/api/v1/watching/titles/{id}/seasons/{seasonNumber}",
            get(season),
        )
        .route("/api/v1/watching/search", get(search))
}

/// What the gateway found with TMDB, best match first. Only a signed read of
/// the search can carry it.
#[derive(Clone, Deserialize)]
pub struct FoundTitles(pub(crate) Vec<Uuid>);

#[derive(FromRow)]
pub(crate) struct Images {
    secure_base_url: String,
    #[sqlx(json)]
    poster_sizes: Vec<String>,
    #[sqlx(json)]
    backdrop_sizes: Vec<String>,
    pub(crate) fresh: bool,
}

impl Images {
    pub(crate) async fn load(pool: &PgPool) -> Result<Self, ApiError> {
        let row = sqlx::query_as(
            "SELECT secure_base_url, poster_sizes, backdrop_sizes,
                id = 'images' AND fetched_at >= (now() AT TIME ZONE 'UTC') - interval '30 days' AS fresh
             FROM tmdb_configuration LIMIT 1",
        ).persistent(*crate::database::PREPARE).fetch_optional(pool).await.map_err(ApiError::mobile)?;
        Ok(row.unwrap_or_else(|| Self {
            secure_base_url: "https://image.tmdb.org/t/p/".into(),
            poster_sizes: vec![],
            backdrop_sizes: vec![],
            fresh: false,
        }))
    }

    fn url(&self, path: Option<&str>, sizes: &[String], preferred: [&str; 3]) -> Option<String> {
        let path = path.filter(|p| !p.is_empty())?;
        let size = preferred
            .into_iter()
            .find(|p| sizes.iter().any(|s| s == p))
            .or_else(|| sizes.last().map(String::as_str))
            .unwrap_or(preferred[0]);
        let base = &self.secure_base_url;
        let slash = if base.ends_with('/') { "" } else { "/" };
        let file = if path.starts_with('/') { "" } else { "/" };
        Some(format!("{base}{slash}{size}{file}{path}"))
    }

    fn poster(&self, path: Option<&str>) -> Option<String> {
        self.url(path, &self.poster_sizes, ["w342", "w185", "original"])
    }
}

// Both the shelf and its children must belong to the caller. A title itself
// is shared and can have no entry, even when another person has watched it.
pub(crate) const FIELDS: &str = r#"SELECT t.id, t.kind, t.tv_status, t.fetched_at,
    t.detail_fetched_at IS NOT NULL AS loaded, t.poster_path, t.backdrop_path,
    e.id AS entry_id, e.updated_at, lower(t.title) AS name, coalesce(e.rating,0) AS score,
    coalesce(logs.last_day, DATE '0001-01-01') AS day,
    jsonb_build_object(
       'id', t.id, 'title', t.title, 'kind', t.kind, 'year', t.year,
       'originalTitle', t.original_title, 'releaseDate', t.release_date,
       'runtimeMinutes', t.runtime_minutes, 'overview', t.overview,
       'genres', t.genres, 'directors', t.credits, 'tmdbId', t.tmdb_id, 'imdbId', t.imdb_id,
       'entry', CASE WHEN e.id IS NOT NULL THEN jsonb_build_object(
           'status', e.status, 'rating', e.rating / 2.0, 'isFavorite', e.liked,
           'topPickPosition', e.favourite_position, 'version', e.version,
           'visibility', CASE WHEN e.visibility = 'followers' THEN 'friends' ELSE e.visibility END,
           'addedAt', to_char(e.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
           'watchCount', logs.n, 'lastWatchedOn', logs.last_day,
           'watchedEpisodeCount', (SELECT count(*) FROM watch_episode_plays p
                WHERE p.entry_id = e.id AND p.user_id = $1 AND p.deleted_at IS NULL),
           'seasonRatingCount', (SELECT count(*) FROM watch_season_ratings r
                WHERE r.entry_id = e.id AND r.user_id = $1 AND r.deleted_at IS NULL),
           'progress', NULL, 'nextEpisode', NULL, 'upcomingEpisode', NULL
       ) END
    )"#;

pub(crate) const JOINS: &str = "FROM screen_titles t
    LEFT JOIN watch_entries e ON e.title_id = t.id AND e.user_id = $1 AND e.deleted_at IS NULL
    CROSS JOIN LATERAL (
        SELECT count(*) AS n, max(l.watched_on) AS last_day FROM watch_logs l
         WHERE l.entry_id = e.id AND l.user_id = $1 AND l.deleted_at IS NULL
    ) logs";

#[derive(FromRow)]
pub(crate) struct Title {
    pub(crate) id: Uuid,
    pub(crate) kind: String,
    tv_status: Option<String>,
    fetched_at: NaiveDateTime,
    loaded: bool,
    poster_path: Option<String>,
    backdrop_path: Option<String>,
    fields: Value,
    keys: Vec<String>,
}

#[derive(FromRow)]
pub(crate) struct Season {
    title_id: Uuid,
    season_number: i32,
    episodes_fetched_at: Option<NaiveDateTime>,
    poster_path: Option<String>,
    fields: Value,
    #[sqlx(json)]
    episodes: Vec<Episode>,
}

#[derive(Deserialize)]
struct Episode {
    number: i32,
    name: Option<String>,
    air_date: Option<NaiveDate>,
    runtime: Option<i32>,
    watched: bool,
    watched_on: Option<NaiveDate>,
}

pub(crate) async fn seasons(
    pool: &PgPool,
    user: &str,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Season>>, ApiError> {
    let mut grouped = HashMap::<Uuid, Vec<Season>>::new();
    if ids.is_empty() {
        return Ok(grouped);
    }
    let rows = sqlx::query_as::<_,Season>(
        "SELECT s.title_id, s.season_number, s.episodes_fetched_at, s.poster_path,
          jsonb_build_object('seasonNumber', s.season_number, 'name', s.name,
              'airDate', s.air_date, 'episodeCount', s.episode_count,
              'rating', r.rating / 2.0, 'ratingVersion', r.version) AS fields,
          coalesce((SELECT jsonb_agg(jsonb_build_object(
              'number', ep.episode_number, 'name', ep.name, 'air_date', ep.air_date,
              'runtime', ep.runtime_minutes, 'watched', p.episode_id IS NOT NULL,
              'watched_on', p.watched_on) ORDER BY ep.episode_number)
            FROM screen_episodes ep
            LEFT JOIN watch_episode_plays p ON p.entry_id = e.id AND p.user_id = $1
               AND p.episode_id = ep.id AND p.deleted_at IS NULL
            WHERE ep.season_id = s.id AND ep.title_id = s.title_id AND ep.season_number = s.season_number
          ), '[]'::jsonb) AS episodes
        FROM screen_seasons s
        LEFT JOIN watch_entries e ON e.title_id = s.title_id AND e.user_id = $1 AND e.deleted_at IS NULL
        LEFT JOIN watch_season_ratings r ON r.entry_id = e.id AND r.user_id = $1
           AND r.season_number = s.season_number AND r.deleted_at IS NULL
        WHERE s.title_id = ANY($2) ORDER BY s.title_id, s.season_number",
    ).bind(user).bind(ids).persistent(*crate::database::PREPARE)
        .fetch_all(pool).await.map_err(ApiError::mobile)?;
    for row in rows {
        grouped.entry(row.title_id).or_default().push(row);
    }
    Ok(grouped)
}

fn names(value: &Value) -> Value {
    Value::Array(
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["name"].as_str())
            .map(crate::nutrition::js_trim)
            .filter(|s| !s.is_empty())
            .map(Value::from)
            .collect(),
    )
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum View {
    List,
    Detail,
    Season(i32),
}

impl Title {
    pub(crate) fn needs_refresh(&self, seasons: &[Season], view: View, now: NaiveDateTime) -> bool {
        if self.kind == "movie" && view == View::List {
            return false;
        }
        let airing = self.kind == "tv"
            && matches!(
                self.tv_status.as_deref(),
                Some("Returning Series" | "In Production")
            );
        let cutoff = now - Duration::days(if airing { 1 } else { 30 });
        if !self.loaded || self.fetched_at < cutoff {
            return true;
        }
        if self.kind != "tv" {
            return false;
        }
        if !matches!(view, View::Season(_))
            && !self.fields["entry"].is_null()
            && (seasons.is_empty() || seasons.iter().any(|s| s.episodes_fetched_at.is_none()))
        {
            return true;
        }
        seasons.last().is_some_and(|s| {
            s.season_number > 0
                && match s.episodes_fetched_at {
                    None => view == View::Detail,
                    Some(at) => at < cutoff,
                }
        })
    }

    pub(crate) fn present(
        self,
        images: &Images,
        seasons: Vec<Season>,
        view: View,
        today: NaiveDate,
    ) -> Value {
        let mut fields = self.fields;
        let poster = images.poster(self.poster_path.as_deref());
        let backdrop = images.url(
            self.backdrop_path.as_deref(),
            &images.backdrop_sizes,
            ["w1280", "w780", "original"],
        );
        fields["posterId"] = json!(poster.as_deref().map(picture_id));
        fields["posterUrl"] = json!(poster);
        fields["largePosterUrl"] = json!(images.url(
            self.poster_path.as_deref(),
            &images.poster_sizes,
            ["w780", "w500", "original"]
        ));
        fields["backdropId"] = json!(backdrop.as_deref().map(picture_id));
        fields["backdropUrl"] = json!(backdrop);
        for key in ["directors", "genres"] {
            fields[key] = names(&fields[key]);
        }
        if view == View::Detail {
            static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^a-z]+").unwrap());
            fields["countries"] = names(&fields["countries"]);
            fields["showStatus"] = match (self.kind.as_str(), self.tv_status.as_deref()) {
                ("tv", Some("Returning Series")) => json!("returning"),
                ("tv", Some(status)) => json!(BREAK.replace_all(&status.to_lowercase(), "_")),
                _ => Value::Null,
            };
        }

        // A later dated, aired regular episode proves an earlier undated one
        // has aired. Specials may be watched, but never advance show progress.
        let ended = matches!(self.tv_status.as_deref(), Some("Ended" | "Canceled"));
        let last_aired = seasons
            .iter()
            .filter(|s| s.season_number > 0)
            .flat_map(|s| {
                s.episodes
                    .iter()
                    .filter(|e| e.air_date.is_some_and(|d| d <= today))
                    .map(|e| (s.season_number, e.number))
            })
            .max();
        let mut summaries = Vec::new();
        let mut progress = Vec::new();
        let (mut total_watched, mut total_aired) = (0, 0);
        let entry = &mut fields["entry"];
        for s in seasons {
            let n = s.season_number;
            if matches!(view, View::Season(wanted) if wanted != n) {
                continue;
            }
            let mut episodes = Vec::new();
            let (mut watched, mut aired) = (0, 0);
            for ep in &s.episodes {
                let has_aired = ep.air_date.map_or_else(
                    || ended || last_aired.is_some_and(|last| last > (n, ep.number)),
                    |d| d <= today,
                );
                if has_aired {
                    aired += 1;
                    watched += i32::from(ep.watched);
                }
                if view == View::Season(n) {
                    episodes.push(json!({"episodeNumber":ep.number,"name":ep.name,"airDate":ep.air_date,
                        "runtimeMinutes":ep.runtime,"hasAired":has_aired,"isWatched":ep.watched,"watchedOn":ep.watched_on}));
                } else if n > 0 && !entry.is_null() {
                    let key = if has_aired && !ep.watched {
                        "nextEpisode"
                    } else if ep.air_date.is_some_and(|d| d > today) {
                        "upcomingEpisode"
                    } else {
                        continue;
                    };
                    if entry[key].is_null() {
                        entry[key] = json!({"seasonNumber":n,"episodeNumber":ep.number,"name":ep.name,"airDate":ep.air_date});
                    }
                }
            }
            if n > 0 && !s.episodes.is_empty() {
                progress.push(json!({"seasonNumber":n,"watchedEpisodeCount":watched,"airedEpisodeCount":aired}));
                total_watched += watched;
                total_aired += aired;
            }
            if view != View::List {
                let mut summary = s.fields;
                let poster = images.poster(s.poster_path.as_deref());
                summary["posterId"] = json!(poster.as_deref().map(picture_id));
                summary["posterUrl"] = json!(poster);
                summary["watchedEpisodeCount"] = json!(s.episodes_fetched_at.map(|_| watched));
                summary["airedEpisodeCount"] = json!(s.episodes_fetched_at.map(|_| aired));
                if view == View::Season(n) {
                    summary["episodes"] = Value::Array(episodes);
                    return summary;
                }
                summaries.push(summary);
            }
        }
        if self.kind == "tv" && !entry.is_null() {
            entry["progress"] = json!({"watchedEpisodeCount":total_watched,"airedEpisodeCount":total_aired,"seasons":progress});
        }
        if view == View::Detail {
            fields["seasons"] = Value::Array(summaries);
        }
        fields
    }
}

pub(crate) async fn detail(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    single(&pool, &user.id, &id, View::Detail, false).await
}

pub(crate) async fn season(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path((id, number)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let Some(n) = number
        .parse::<i32>()
        .ok()
        .filter(|n| (0..=1000).contains(n) && n.to_string() == number)
    else {
        return Ok(not_found("Season not found."));
    };
    single(&pool, &user.id, &id, View::Season(n), false).await
}

pub(crate) async fn single(
    pool: &PgPool,
    user: &str,
    raw: &str,
    view: View,
    stale: bool,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(raw) else {
        return Ok(not_found("Title not found."));
    };
    let extra = if view == View::Detail {
        r#" || jsonb_build_object('originalLanguage', t.original_language, 'countries', t.production_countries,
            'cast', coalesce((SELECT jsonb_agg(jsonb_build_object(
                'name', person->>'name', 'character', nullif(person->>'character','')) ORDER BY ord)
                FROM jsonb_array_elements(t.top_cast) WITH ORDINALITY AS people(person, ord)), '[]'::jsonb),
            'diary', coalesce((SELECT jsonb_agg(jsonb_build_object(
                'id', l.id, 'seasonNumber', l.season_number, 'watchedOn', l.watched_on,
                'loggedAt', to_char(l.logged_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                'rating', l.rating / 2.0, 'isRewatch', l.rewatch, 'review', l.review,
                'tags', l.tags, 'version', l.version)
                ORDER BY coalesce(l.watched_on, DATE '0001-01-01') DESC, l.logged_at DESC, l.id)
                FROM watch_logs l WHERE l.entry_id = e.id AND l.user_id = $1 AND l.deleted_at IS NULL), '[]'::jsonb)
        )"#
    } else {
        ""
    };
    let sql =
        format!("{FIELDS} {extra} AS fields, ARRAY[]::text[] AS keys {JOINS} WHERE t.id = $2");
    let Some(row) = sqlx::query_as::<_, Title>(&sql)
        .bind(user)
        .bind(id)
        .persistent(*crate::database::PREPARE)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::mobile)?
    else {
        return Ok(not_found("Title not found."));
    };
    if matches!(view, View::Season(_)) && row.kind != "tv" {
        return Ok(not_found("Season not found."));
    }
    if !row.loaded {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let seasons = if row.kind == "tv" {
        seasons(pool, user, &[id])
            .await?
            .remove(&id)
            .unwrap_or_default()
    } else {
        vec![]
    };
    if let View::Season(n) = view {
        let Some(requested) = seasons.iter().find(|s| s.season_number == n) else {
            return Ok(not_found("Season not found."));
        };
        if requested.episodes_fetched_at.is_none() {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
    }
    let images = Images::load(pool).await?;
    let now = Utc::now().naive_utc();
    // loadSeason only reads stored picture options. Unlike getCatalogTitle
    // and presentEntries it never schedules a configuration refresh.
    if !stale && ((view == View::Detail && !images.fresh) || row.needs_refresh(&seasons, view, now))
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(row.present(&images, seasons, view, now.date())).into_response())
}
fn encode(parts: &[String]) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(parts).unwrap())
}

fn cursor(raw: &str) -> Option<Vec<String>> {
    let parts: Vec<String> = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
    let [list, sort, keys @ .., id] = parts.as_slice() else {
        return None;
    };
    if list != "titles" || Uuid::parse_str(id).ok()?.to_string() != *id || encode(&parts) != raw {
        return None;
    }

    let valid = match (sort.as_str(), keys) {
        ("updated", [time]) => is_timestamp(time),
        ("title", [title]) => !title.contains('\0'),
        ("rating", [score, title]) => {
            !title.contains('\0')
                && (1..=9).contains(&score.len())
                && score.bytes().all(|b| b.is_ascii_digit())
        }
        ("watched", [day, title]) => {
            static DAY: LazyLock<Regex> = LazyLock::new(|| {
                Regex::new(r"^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$").unwrap()
            });
            DAY.is_match(day) && !title.contains('\0')
        }
        _ => false,
    };
    valid.then_some(parts)
}

struct Page<'a> {
    sort: &'a str,
    kind: Option<&'a str>,
    favorite: bool,
    statuses: Vec<&'a str>,
    after: Option<Vec<String>>,
    limit: usize,
}

fn page(params: &[(String, String)]) -> Result<Page<'_>, Vec<Value>> {
    let mut issues = Vec::new();
    let raw = param(params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 100"}));
    }
    let raw_cursor = param(params, "cursor");
    let after = raw_cursor.and_then(cursor);
    if raw_cursor.is_some() && after.is_none() {
        issues.push(
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list"}),
        );
    }

    let kind = param(params, "kind");
    if !matches!(kind, None | Some("movie" | "tv")) {
        issues.push(json!({"path":"kind","message":"kind must be one of movie, tv"}));
    }
    let statuses: Vec<_> = param(params, "status")
        .into_iter()
        .flat_map(|s| s.split(','))
        .collect();
    if statuses.iter().any(|s| {
        !matches!(
            *s,
            "watchlist" | "watched" | "watching" | "finished" | "paused" | "dropped"
        )
    }) {
        issues.push(json!({"path":"status","message":"status must be one or more of watchlist, watched, watching, finished, paused, dropped"}));
    }
    let favorite = param(params, "isFavorite");
    if !matches!(favorite, None | Some("true")) {
        issues.push(json!({"path":"isFavorite","message":"isFavorite must be one of true"}));
    }
    let sort = param(params, "sort").unwrap_or("updated");
    if !matches!(sort, "updated" | "watched" | "rating" | "title") {
        issues.push(
            json!({"path":"sort","message":"sort must be one of updated, watched, rating, title"}),
        );
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Err(issues);
    };
    if after.as_ref().is_some_and(|parts| parts[1] != sort) {
        return Err(vec![
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list and sort"}),
        ]);
    }
    Ok(Page {
        sort,
        statuses,
        kind,
        favorite: favorite.is_some(),
        after,
        limit,
    })
}

// Cursor keys use the database's case folding and full timestamp precision.
// Only fixed expressions vary. The client values are all bound separately.
fn list_sql(sort: &str) -> String {
    let (keys, order, past) = match sort {
        "title" => (
            "name",
            "name, entry_id",
            "(name, entry_id) > ($5[1], $5[2]::uuid)",
        ),
        "watched" => (
            "day::text, name",
            "day DESC, name, entry_id",
            "day < $5[1]::date OR (day = $5[1]::date AND (name,entry_id) > ($5[2],$5[3]::uuid))",
        ),
        "rating" => (
            "score::text, name",
            "score DESC, name, entry_id",
            "score < $5[1]::integer OR (score = $5[1]::integer AND (name,entry_id) > ($5[2],$5[3]::uuid))",
        ),
        _ => (
            "to_char(updated_at, 'YYYY-MM-DD HH24:MI:SS.US')",
            "updated_at DESC, entry_id",
            "updated_at < $5[1]::timestamp OR (updated_at = $5[1]::timestamp AND entry_id > $5[2]::uuid)",
        ),
    };
    format!(
        "WITH shelf AS ({FIELDS} AS fields {JOINS}
        WHERE e.id IS NOT NULL AND ($2::text IS NULL OR e.kind = $2)
          AND (cardinality($3::text[]) = 0 OR e.status = ANY($3))
          AND (NOT $4::boolean OR e.liked))
        SELECT shelf.*, ARRAY['titles',$6::text,{keys},entry_id::text] AS keys
        FROM shelf WHERE $5::text[] IS NULL OR {past} ORDER BY {order} LIMIT $7"
    )
}

pub(crate) async fn titles(
    direct: Option<Extension<crate::web_watching::Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let page = match page(&params) {
        Ok(page) => page,
        Err(issues) => return Ok(invalid(issues)),
    };
    let mut rows = sqlx::query_as::<_, Title>(&list_sql(page.sort))
        .bind(&user.id)
        .bind(page.kind)
        .bind(page.statuses)
        .bind(page.favorite)
        .bind(page.after.as_ref().map(|parts| &parts[2..]))
        .bind(page.sort)
        .bind(page.limit as i64 + 1)
        .persistent(*crate::database::PREPARE)
        .fetch_all(&pool)
        .await
        .map_err(ApiError::mobile)?;
    let next_cursor = (rows.len() > page.limit).then(|| encode(&rows[page.limit - 1].keys));
    rows.truncate(page.limit);
    if rows.is_empty() {
        return Ok(Json(json!({"items":[],"nextCursor":null})).into_response());
    }
    let images = Images::load(&pool).await?;

    let ids: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "tv")
        .map(|row| row.id)
        .collect();
    let mut grouped = seasons(&pool, &user.id, &ids).await?;
    let now = Utc::now().naive_utc();
    let mut items = Vec::new();
    let mut renew = Vec::new();
    for row in rows {
        let seasons = grouped.remove(&row.id).unwrap_or_default();
        if row.needs_refresh(&seasons, View::List, now) {
            renew.push(row.id);
        }
        items.push(row.present(&images, seasons, View::List, now.date()));
    }
    if !schedule(direct, &user.id, !images.fresh, renew).await? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(json!({"items":items,"nextCursor":next_cursor})).into_response())
}

pub(crate) async fn schedule(
    direct: Option<Extension<crate::web_watching::Direct>>,
    user: &str,
    images: bool,
    renew: Vec<Uuid>,
) -> Result<bool, ApiError> {
    let Some(Extension(writer)) = direct else {
        return Ok(!images && renew.is_empty());
    };
    if images {
        writer.schedule(user, "refresh-images", json!({})).await?;
    }
    for ids in renew.chunks(100) {
        writer
            .schedule(user, "refresh-shows", json!({"titleIds":ids}))
            .await?;
    }
    Ok(true)
}

/// Adds what is stored about each title, and the caller's own entry, to a
/// search that the gateway made. TMDB and the stored results of it stay there.
pub(crate) async fn search(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    found: Option<Extension<FoundTitles>>,
    direct: Option<Extension<crate::web_watching::Direct>>,
) -> Result<Response, ApiError> {
    let Some(Extension(FoundTitles(found))) = found else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let sql = format!(
        "{FIELDS} AS fields, ARRAY[]::text[] AS keys {JOINS}
         WHERE t.id = ANY($2) ORDER BY array_position($2::uuid[], t.id)"
    );
    let rows = sqlx::query_as::<_, Title>(&sql)
        .bind(&user.id)
        .bind(&found)
        .persistent(*crate::database::PREPARE)
        .fetch_all(&pool)
        .await
        .map_err(ApiError::mobile)?;
    let images = Images::load(&pool).await?;
    let added = |row: &Title| !row.fields["entry"].is_null();
    let shows: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "tv" && added(row))
        .map(|row| row.id)
        .collect();
    let mut grouped = seasons(&pool, &user.id, &shows).await?;
    let now = Utc::now().naive_utc();
    let mut items = Vec::new();
    let mut renew = Vec::new();
    for row in rows {
        let seasons = grouped.remove(&row.id).unwrap_or_default();
        // Only a title of the caller's own is renewed when it is shown.
        if added(&row) && row.needs_refresh(&seasons, View::List, now) {
            renew.push(row.id);
        }
        items.push(row.present(&images, seasons, View::List, now.date()));
    }
    if !schedule(
        direct,
        &user.id,
        !images.fresh && items.iter().any(|v| !v["entry"].is_null()),
        renew,
    )
    .await?
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(json!({"items":items,"nextCursor":null})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_cursor_is_canonical_and_specific_to_the_sort() {
        let mut keys = vec![
            "titles".to_owned(),
            "watched".into(),
            "0001-01-01".into(),
            "春".into(),
            Uuid::nil().to_string(),
        ];
        let raw = encode(&keys);
        assert_eq!(cursor(&raw).unwrap(), keys);
        assert!(cursor(&(raw.clone() + "=")).is_none());
        assert!(page(&[("cursor".into(), raw)]).is_err());
        keys[1] = "rating".into();
        assert!(cursor(&encode(&keys)).is_none());
        keys[2] = "9".into();
        assert_eq!(cursor(&encode(&keys)).unwrap(), keys);
    }

    #[test]
    fn current_season_expires_after_one_day_for_airing_shows() {
        let now = Utc::now().naive_utc();
        let mut title = Title {
            id: Uuid::nil(),
            kind: "tv".into(),
            tv_status: Some("In Production".into()),
            fetched_at: now,
            loaded: true,
            poster_path: None,
            backdrop_path: None,
            fields: json!({"entry":{}}),
            keys: vec![],
        };
        let seasons = [Season {
            title_id: title.id,
            season_number: 1,
            episodes_fetched_at: Some(now - Duration::days(1)),
            poster_path: None,
            fields: json!({}),
            episodes: vec![],
        }];
        assert!(!title.needs_refresh(&seasons, View::Detail, now));
        assert!(title.needs_refresh(&seasons, View::List, now + Duration::milliseconds(1)));
        assert!(title.needs_refresh(&[], View::List, now));
        title.tv_status = Some("Ended".into());
        assert!(!title.needs_refresh(&seasons, View::Season(1), now + Duration::days(29)));
        assert!(title.needs_refresh(&seasons, View::Detail, now + Duration::days(30)));
        title.kind = "movie".into();
        title.loaded = false;
        assert!(!title.needs_refresh(&[], View::List, now));
        assert!(title.needs_refresh(&[], View::Detail, now));
    }
}
