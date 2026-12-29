//! Shared catalog details and private mobile picks. Bun owns TMDB requests,
//! including the background refreshes scheduled by otherwise cached reads.
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ApiError, User,
    database::PREPARE,
    parse_uuid,
    screen_titles::{self, FIELDS, JOINS, Title, View},
    web_watching::{self, SUMMARY},
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/watching/top-picks", get(picks))
        .route("/api/watching/titles/{id}", get(title))
}

pub(crate) async fn picks(
    direct: Option<Extension<crate::web_watching::Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // The shelf join scopes the entry and its children to this user. Slots
    // are unique per kind and independent of the entry's liked flag.
    let rows = sqlx::query_as::<_, Title>(&format!(
        "{FIELDS} AS fields, ARRAY[]::text[] AS keys {JOINS}
         WHERE e.favourite_position IS NOT NULL ORDER BY e.favourite_position"
    ))
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    if rows.is_empty() {
        return Ok(Json(json!({"movie": [], "tv": []})).into_response());
    }
    let images = screen_titles::Images::load(&pool).await?;
    let mut renew = Vec::new();
    let ids: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "tv")
        .map(|row| row.id)
        .collect();
    let mut grouped = screen_titles::seasons(&pool, &user.id, &ids).await?;
    let now = Utc::now().naive_utc();
    let mut movie = Vec::new();
    let mut tv = Vec::new();
    for row in rows {
        let seasons = grouped.remove(&row.id).unwrap_or_default();
        if row.needs_refresh(&seasons, View::List, now) {
            renew.push(row.id);
        }
        let group = if row.kind == "tv" {
            &mut tv
        } else {
            &mut movie
        };
        group.push(row.present(&images, seasons, View::List, now.date()));
    }
    if !screen_titles::schedule(direct, &user.id, !images.fresh, renew).await? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(json!({ "movie": movie, "tv": tv })).into_response())
}

pub(crate) async fn title(
    State(pool): State<PgPool>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    cached_title(pool, raw, false).await
}

pub(crate) async fn cached_title(
    pool: PgPool,
    raw: String,
    allow_stale: bool,
) -> Result<Response, ApiError> {
    let missing = || ApiError::not_found("Title not found");
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    // The web page reads only the shared catalog. A show with no regular
    // season is fresh if its detail is fresh. Only the latest regular season
    // can trigger a follow-up refresh here.
    let (fields, refresh) = sqlx::query_as::<_, (Value, bool)>(&format!(
        r#"
        SELECT {SUMMARY} || jsonb_build_object(
            'originalLanguage', t.original_language,
            'productionCountries', coalesce(t.production_countries, '[]'),
            'cast', coalesce(t.top_cast, '[]'), 'tvStatus', t.tv_status,
            'seasonCount', t.season_count, 'episodeCount', t.episode_count,
            'fetchedAt', to_char(t.fetched_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
            'detailFetchedAt', to_char(t.detail_fetched_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')),
            t.detail_fetched_at IS NULL OR t.fetched_at < cutoff OR
            (t.kind = 'tv' AND coalesce((
                SELECT s.episodes_fetched_at IS NULL OR s.episodes_fetched_at < cutoff
                  FROM screen_seasons s WHERE s.title_id = t.id AND s.season_number > 0
                 ORDER BY s.season_number DESC LIMIT 1
            ), false))
        FROM screen_titles t
        CROSS JOIN LATERAL (SELECT (now() AT TIME ZONE 'UTC') -
            CASE WHEN t.kind = 'tv' AND t.tv_status IN ('Returning Series', 'In Production')
                 THEN interval '1 day' ELSE interval '30 days' END AS cutoff) freshness
        WHERE t.id = $1"#
    ))
    .bind(id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load title"))?
    .ok_or_else(missing)?;
    if refresh && !allow_stale {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let images = web_watching::Images::load(&pool)
        .await
        .map_err(|_| ApiError::Web(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load title"))?;
    #[cfg(feature = "native-auth")]
    let images = if allow_stale && images.is_none() {
        Some(web_watching::Images::for_catalogue(&pool).await?)
    } else {
        images
    };
    let Some(images) = images else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    // The summary consumes credits to build the director line. Full detail
    // also includes the original structured credits.
    let credits = fields["credits"].as_array().cloned().unwrap_or_default();
    let mut title = images.present(fields);
    title["credits"] = Value::Array(credits);
    Ok(Json(json!({ "title": title })).into_response())
}
