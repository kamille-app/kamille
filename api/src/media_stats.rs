//! Mobile reading and watching charts use calendar days stored on the diary,
//! with the saved time zone needed only when the caller omits the end date.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{
    ApiError, User,
    pagination::{invalid, param},
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/books/statistics", get(books))
        .route("/api/v1/watching/statistics", get(watching))
}

pub(crate) struct Range<'a> {
    pub(crate) interval: &'a str,
    pub(crate) from: Option<NaiveDate>,
    pub(crate) to: NaiveDate,
}

fn day(params: &[(String, String)], name: &str, issues: &mut Vec<Value>) -> Option<NaiveDate> {
    let raw = param(params, name)?;
    let parsed = raw
        .parse::<NaiveDate>()
        .ok()
        .filter(|date| ("1900-01-01"..="2100-12-31").contains(&raw) && date.to_string() == raw);
    if parsed.is_none() {
        issues.push(json!({
            "path": name,
            "message": format!("{name} must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31")
        }));
    }
    parsed
}

impl<'a> Range<'a> {
    pub(crate) async fn read(
        pool: &PgPool,
        user_id: &str,
        params: &'a [(String, String)],
    ) -> Result<Self, Response> {
        let mut issues = Vec::new();
        let interval = param(params, "interval").unwrap_or("week");
        if !matches!(interval, "day" | "week" | "month") {
            issues.push(
                json!({"path": "interval", "message": "interval must be one of day, week, month"}),
            );
        }
        let from = day(params, "from", &mut issues);
        let to = day(params, "to", &mut issues);
        if !issues.is_empty() {
            return Err(invalid(issues));
        }
        let to = match to {
            Some(day) => day,
            None => sqlx::query_scalar::<_, NaiveDate>(
                "SELECT (current_timestamp AT TIME ZONE coalesce((
                     SELECT z.name FROM user_preferences p
                     JOIN pg_timezone_names z ON lower(z.name) = lower(p.preferences ->> 'timezone')
                     WHERE p.user_id = $1 LIMIT 1
                 ), 'UTC'))::date",
            )
            .bind(user_id)
            .persistent(*crate::database::PREPARE)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::mobile(e).into_response())?,
        };
        let range = Self { interval, from, to };
        if let Some(message) = range.error() {
            return Err(invalid(vec![json!({"path": "from", "message": message})]));
        }
        Ok(range)
    }

    fn error(&self) -> Option<&'static str> {
        if self.from.is_some_and(|from| from > self.to) {
            return Some("from must not be after to");
        }
        if self.interval == "day"
            && self
                .from
                .is_none_or(|from| (self.to - from).num_days() >= 366)
        {
            return Some("from must be at most 366 days back with interval=day");
        }
        None
    }

    pub(crate) fn start(&self) -> NaiveDate {
        self.from
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(1900, 1, 1).unwrap())
    }

    pub(crate) fn align(&self, date: NaiveDate) -> NaiveDate {
        match self.interval {
            "month" => date.with_day(1).unwrap(),
            "week" => date.week(Weekday::Mon).first_day(),
            _ => date,
        }
    }

    // week-series.ts keeps the most recent 1,400 buckets. For an open start,
    // omit leading zeros and return [] if even the last activity fell off.
    pub(crate) fn dates<T>(&self, buckets: &BTreeMap<NaiveDate, T>) -> Vec<NaiveDate> {
        let first_point = buckets.keys().next().copied();
        let Some(first) = self.from.or(first_point) else {
            return vec![];
        };
        let first = self.align(first);
        let mut date = self.align(self.to);
        let mut dates = Vec::new();
        while date >= first && dates.len() < 1400 {
            dates.push(date);
            date = match self.interval {
                "month" => date - Months::new(1),
                "week" => date - Days::new(7),
                _ => date - Days::new(1),
            };
        }
        if self.from.is_none() && buckets.keys().next_back() < dates.last() {
            return vec![];
        }
        dates.reverse();
        dates
    }

    pub(crate) fn response(&self, totals: Value, series: Vec<Value>) -> Response {
        Json(json!({
            "interval": self.interval, "from": self.from, "to": self.to,
            "totals": totals, "series": series,
        }))
        .into_response()
    }
}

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
    let range = match Range::read(&pool, &user.id, &params).await {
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
    Ok(range.response(
        json!({
            "finishedCount": finished, "startedCount": started, "pageCount": pages,
            "averageRating": ratings.average(), "readingCount": reading,
        }),
        series,
    ))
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
    let range = match Range::read(&pool, &user.id, &params).await {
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
    range.response(
        json!({
            "movieCount": movies, "episodeCount": episodes, "watchedMinutes": watched_minutes,
            "averageRating": ratings.average(), "rewatchCount": rewatches,
        }),
        series,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn days_require_canonical_dates_and_a_bounded_inclusive_range() {
        let mut issues = vec![];
        for raw in ["1899-12-31", "2025-02-29", "2026-2-03", "2101-01-01", ""] {
            assert_eq!(
                day(&[("from".into(), raw.into())], "from", &mut issues),
                None
            );
        }
        assert_eq!(issues.len(), 5);
        let mut range = Range {
            interval: "day",
            from: None,
            to: date("2024-12-31"),
        };
        assert!(range.error().is_some());
        range.from = Some(date("2024-01-01"));
        assert_eq!(range.error(), None);
        assert_eq!(range.dates(&BTreeMap::<_, ()>::new()).len(), 366);
        range.from = Some(date("2023-12-31"));
        assert!(range.error().is_some());
        range.from = Some(date("2025-01-01"));
        assert_eq!(range.error(), Some("from must not be after to"));
    }

    #[test]
    fn partial_buckets_are_aligned_and_empty_intervals_are_filled() {
        let mut range = Range {
            interval: "week",
            from: Some(date("2026-02-01")),
            to: date("2026-02-09"),
        };
        let empty = BTreeMap::<_, ()>::new();
        assert_eq!(
            range.dates(&empty),
            ["2026-01-26", "2026-02-02", "2026-02-09"].map(date)
        );
        range.interval = "month";
        range.from = Some(date("2025-12-31"));
        assert_eq!(
            range.dates(&empty),
            ["2025-12-01", "2026-01-01", "2026-02-01"].map(date)
        );
        range.from = None;
        assert!(range.dates(&empty).is_empty());
        let mut buckets = BTreeMap::from([(date("1900-01-01"), ())]);
        assert!(range.dates(&buckets).is_empty());
        buckets.insert(date("2026-02-01"), ());
        let retained = range.dates(&buckets);
        assert_eq!(retained.len(), 1400);
        assert_eq!(retained.last(), Some(&date("2026-02-01")));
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
