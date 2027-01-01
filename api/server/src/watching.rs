//! Favourites is PUT-only. Diary and shelf reads can trigger TMDB refreshes,
//! and import status reads can fail stalled jobs. Those stay on the writer.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Datelike, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User, query_number};
use kamille_platform::preferences::{self, Shared};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/watching/sharing", get(sharing))
        .route("/api/watching/stats", get(stats))
}

async fn sharing(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let sharing = sharing_of(&pool, &user.id)
        .await
        .map_err(|e| ApiError::database(e, "Failed to load sharing"))?;
    Ok(Json(json!({ "sharing": sharing })))
}

pub(crate) async fn sharing_of(pool: &PgPool, user: &str) -> Result<Value, sqlx::Error> {
    let default = preferences::default_visibility(pool, user, Shared::Watching).await?;
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'defaultVisibility', $2::text,
            'counts', jsonb_build_object(
                'public', count(*) FILTER (WHERE visibility = 'public'),
                'followers', count(*) FILTER (WHERE visibility = 'followers'),
                'private', count(*) FILTER (WHERE visibility = 'private')
            )
         )
         FROM watch_entries
         WHERE user_id = $1 AND deleted_at IS NULL",
    )
    .bind(user)
    .bind(default)
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await
}

fn stats_year(params: &[(String, String)]) -> Result<i32, Vec<&'static str>> {
    let Some((_, raw)) = params
        .iter()
        .find(|(key, _)| key == "year")
        .filter(|(_, raw)| !raw.is_empty())
    else {
        return Ok(Utc::now().year());
    };
    let year = query_number(raw);
    if !year.is_finite() {
        return Err(vec!["must be a number"]);
    }
    let mut errors = Vec::new();
    if year.fract() != 0.0 {
        errors.push("must be an integer");
    }
    if year < 1.0 {
        errors.push("must be at least 1");
    } else if year > 3000.0 {
        errors.push("must be at most 3000");
    }
    if errors.is_empty() {
        Ok(year as i32)
    } else {
        Err(errors)
    }
}

#[derive(FromRow)]
pub(crate) struct Totals {
    pub(crate) films_watched: i64,
    pub(crate) episodes_watched: i64,
    pub(crate) minutes_watched: i64,
    #[sqlx(json)]
    pub(crate) distribution: BTreeMap<i16, i64>,
    #[sqlx(json)]
    status_counts: BTreeMap<String, i64>,
}

impl Totals {
    pub(crate) fn rating_summary(&self) -> (i64, Option<f64>) {
        let count: i64 = self.distribution.values().sum();
        let sum: i64 = self
            .distribution
            .iter()
            .map(|(&rating, n)| i64::from(rating) * n)
            .sum();
        (
            count,
            (count != 0).then(|| (sum as f64 / count as f64 * 100.0).round() / 100.0),
        )
    }

    pub(crate) fn response(mut self, year: i32) -> Value {
        for rating in 1..=10 {
            self.distribution.entry(rating).or_default();
        }
        for status in [
            "watchlist",
            "watched",
            "watching",
            "finished",
            "paused",
            "dropped",
        ] {
            self.status_counts.entry(status.to_owned()).or_default();
        }
        let (count, average) = self.rating_summary();
        let round = |value: f64| (value * 100.0).round() / 100.0;
        json!({
            "year": year,
            "filmsWatched": self.films_watched,
            "minutesWatched": self.minutes_watched,
            "hoursWatched": round(self.minutes_watched as f64 / 60.0),
            "averageRating": average,
            "ratingCount": count,
            "distribution": self.distribution,
            "statusCounts": self.status_counts,
        })
    }
}

async fn stats(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let year = match stats_year(&params) {
        Ok(year) => year,
        Err(errors) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": "Invalid request payload",
                    "details": { "formErrors": [], "fieldErrors": { "year": errors } },
                })),
            )
                .into_response());
        }
    };

    let totals = year_totals(&pool, &user.id, year)
        .await
        .map_err(|e| ApiError::database(e, "Failed to load watching stats"))?;
    Ok(Json(totals.response(year)).into_response())
}

pub(crate) async fn year_totals(
    pool: &PgPool,
    user_id: &str,
    year: i32,
) -> Result<Totals, sqlx::Error> {
    // A show log contributes its rating, but only episode plays contribute
    // TV minutes. Shelf counts are independent of the selected year.
    sqlx::query_as(
        "WITH logs AS (
            SELECT l.rating, count(*) AS n,
                   count(*) FILTER (WHERE t.kind = 'movie') AS films,
                   sum(t.runtime_minutes) FILTER (WHERE t.kind = 'movie') AS minutes
            FROM watch_logs l
            JOIN watch_entries e ON e.id = l.entry_id AND e.user_id = l.user_id
            JOIN screen_titles t ON t.id = e.title_id
            WHERE l.user_id = $1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL
              AND l.watched_on BETWEEN $2::text::date AND $3::text::date
            GROUP BY l.rating
         ), plays AS (
            SELECT count(*) AS episodes, sum(ep.runtime_minutes) AS minutes
            FROM watch_entries e
            JOIN watch_episode_plays p ON p.entry_id = e.id AND p.user_id = e.user_id
            JOIN screen_episodes ep ON ep.id = p.episode_id
            WHERE e.user_id = $1 AND e.deleted_at IS NULL AND p.deleted_at IS NULL
              AND p.watched_on BETWEEN $2::text::date AND $3::text::date
         ), statuses AS (
            SELECT status, count(*) AS n FROM watch_entries
            WHERE user_id = $1 AND deleted_at IS NULL GROUP BY status
         )
         SELECT COALESCE(sum(films), 0)::bigint AS films_watched,
                (SELECT episodes FROM plays) AS episodes_watched,
                COALESCE(sum(minutes), 0)::bigint
                    + COALESCE((SELECT minutes FROM plays), 0) AS minutes_watched,
                COALESCE(jsonb_object_agg(rating, n) FILTER (WHERE rating IS NOT NULL),
                         '{}'::jsonb) AS distribution,
                COALESCE((SELECT jsonb_object_agg(status, n) FROM statuses),
                         '{}'::jsonb) AS status_counts
         FROM logs",
    )
    .bind(user_id)
    .bind(format!("{year}-01-01"))
    .bind(format!("{year}-12-31"))
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await
}
