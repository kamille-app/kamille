//! Mobile reading and watching charts use calendar days stored on the diary,
//! with the saved time zone needed only when the caller omits the end date.
use std::collections::BTreeMap;

use axum::{
    Extension, Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde_json::json;
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User, stats_period::Range, stats_range};

#[derive(Default)]
struct Ratings {
    sum: f64,
    count: i64,
}

impl Ratings {
    fn average(&self) -> Option<f64> {
        (self.count > 0).then(|| (self.sum / self.count as f64 * 100.0).round() / 100.0)
    }
}

#[derive(FromRow)]
struct Reads {
    date: NaiveDate,
    finished: i64,
    pages: i64,
    stars: f64,
    rated: i64,
}

pub(crate) async fn books(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let range = match stats_range(&pool, &user.id, &params).await {
        Ok(range) => range,
        Err(response) => return Ok(response),
    };

    // Starts are independent of finishes. The current shelf count is unbounded.
    let (started, reading): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM reading_sessions s
                 JOIN reading_entries e ON e.id = s.entry_id AND e.user_id = s.user_id
                 WHERE s.user_id = $1 AND s.deleted_at IS NULL AND e.deleted_at IS NULL
                   AND s.started_on BETWEEN $2 AND $3),
                (SELECT count(*) FROM reading_entries WHERE user_id = $1
                   AND deleted_at IS NULL AND status = 'currently_reading')",
    )
    .bind(&user.id)
    .bind(range.start())
    .bind(range.to)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;

    let rows = sqlx::query_as::<_, Reads>(
        "SELECT date_trunc($4, s.finished_on::timestamp)::date AS date,
                count(*) AS finished, coalesce(sum(b.page_count), 0) AS pages,
                coalesce(sum(e.rating), 0)::float8 AS stars, count(e.rating) AS rated
         FROM reading_sessions s
         JOIN reading_entries e ON e.id = s.entry_id AND e.user_id = s.user_id
         JOIN books b ON b.id = e.book_id
         WHERE s.user_id = $1 AND s.deleted_at IS NULL AND e.deleted_at IS NULL
           AND s.finished_on BETWEEN $2 AND $3
         GROUP BY 1",
    )
    .bind(&user.id)
    .bind(range.start())
    .bind(range.to)
    .bind(range.interval)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;

    let mut buckets = BTreeMap::new();
    let (mut finished, mut pages) = (0_i64, 0_i64);
    let mut ratings = Ratings::default();
    for row in rows {
        finished += row.finished;
        pages += row.pages;
        ratings.sum += row.stars;
        ratings.count += row.rated;
        buckets.insert(row.date, (row.finished, row.pages));
    }
    let series = range
        .dates(&buckets)
        .into_iter()
        .map(|date| {
            let (count, pages) = buckets.get(&date).copied().unwrap_or_default();
            json!({"date": date, "finishedCount": count, "pageCount": pages})
        })
        .collect();
    Ok(Json(range.body(
        json!({
            "finishedCount": finished, "startedCount": started, "pageCount": pages,
            "averageRating": ratings.average(), "readingCount": reading,
        }),
        series,
    ))
    .into_response())
}

#[derive(FromRow)]
struct Watches {
    date: NaiveDate,
    movies: i64,
    episodes: i64,
    minutes: i64,
    rewatches: i64,
    stars: f64,
    rated: i64,
}

pub(crate) async fn watching(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let range = match stats_range(&pool, &user.id, &params).await {
        Ok(range) => range,
        Err(response) => return Ok(response),
    };

    // Show logs contribute stars only. Convert to stars before averaging, unlike
    // the annual /stats route. An unknown runtime still counts as a watch.
    let rows = sqlx::query_as::<_, Watches>(
        "WITH events AS (
             SELECT l.watched_on, e.kind, t.runtime_minutes, l.rating, l.rewatch
             FROM watch_logs l
             JOIN watch_entries e ON e.id = l.entry_id AND e.user_id = l.user_id
             JOIN screen_titles t ON t.id = e.title_id
             WHERE l.user_id = $1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL
               AND l.watched_on BETWEEN $2 AND $3
             UNION ALL
             SELECT p.watched_on, 'episode', ep.runtime_minutes, NULL, false
             FROM watch_episode_plays p
             JOIN watch_entries e ON e.id = p.entry_id AND e.user_id = p.user_id
             JOIN screen_episodes ep ON ep.id = p.episode_id
             WHERE p.user_id = $1 AND p.deleted_at IS NULL AND e.deleted_at IS NULL
               AND p.watched_on BETWEEN $2 AND $3
         )
         SELECT date_trunc($4, watched_on::timestamp)::date AS date,
                count(*) FILTER (WHERE kind = 'movie') AS movies,
                count(*) FILTER (WHERE kind = 'episode') AS episodes,
                coalesce(sum(runtime_minutes) FILTER (WHERE kind <> 'tv'), 0) AS minutes,
                count(*) FILTER (WHERE kind = 'movie' AND rewatch) AS rewatches,
                coalesce(sum(rating), 0)::float8 / 2 AS stars, count(rating) AS rated
         FROM events GROUP BY 1",
    )
    .bind(&user.id)
    .bind(range.start())
    .bind(range.to)
    .bind(range.interval)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(watching_response(&range, rows))
}

fn watching_response(range: &Range<'_>, rows: Vec<Watches>) -> Response {
    let mut buckets = BTreeMap::new();
    let (mut movies, mut episodes, mut rewatches) = (0_i64, 0_i64, 0_i64);
    let mut ratings = Ratings::default();
    for row in rows {
        movies += row.movies;
        episodes += row.episodes;
        rewatches += row.rewatches;
        ratings.sum += row.stars;
        ratings.count += row.rated;
        if row.movies + row.episodes > 0 {
            buckets.insert(row.date, (row.movies, row.episodes, row.minutes));
        }
    }
    // Integer minutes survive the reference's round-to-hundredths of an hour
    // and back. Only retained buckets contribute to the displayed total.
    let mut watched_minutes = 0_i64;
    let series = range
        .dates(&buckets)
        .into_iter()
        .map(|date| {
            let (movies, episodes, minutes) = buckets.get(&date).copied().unwrap_or_default();
            watched_minutes += minutes;
            json!({
                "date": date, "movieCount": movies, "episodeCount": episodes,
                "watchedMinutes": minutes,
            })
        })
        .collect();
    Json(range.body(
        json!({
            "movieCount": movies, "episodeCount": episodes, "watchedMinutes": watched_minutes,
            "averageRating": ratings.average(), "rewatchCount": rewatches,
        }),
        series,
    ))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[tokio::test]
    async fn show_logs_only_affect_ratings_and_old_movies_only_affect_totals() {
        let range = Range {
            interval: "week",
            from: None,
            to: date("2026-02-09"),
        };
        let response = watching_response(
            &range,
            vec![
                Watches {
                    date: date("1900-01-01"),
                    movies: 1,
                    episodes: 0,
                    minutes: 91,
                    rewatches: 1,
                    stars: 5.0,
                    rated: 1,
                },
                Watches {
                    date: date("2026-02-09"),
                    movies: 0,
                    episodes: 0,
                    minutes: 0,
                    rewatches: 0,
                    stars: 8.0,
                    rated: 2,
                },
            ],
        );
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["series"], json!([]));
        assert_eq!(
            body["totals"],
            json!({
                "movieCount": 1, "episodeCount": 0, "watchedMinutes": 0,
                "averageRating": 4.33, "rewatchCount": 1
            })
        );
    }
}
