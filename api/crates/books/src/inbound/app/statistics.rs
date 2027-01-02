//! The app's reading charts use calendar days stored on the diary,
//! with the saved time zone needed only when the caller omits the end date.
use axum::{
    Extension, Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use kamille_platform::{database, input::stats_range, reply::ApiError};
use kamille_shared::{auth::User, stats_period::Ratings};
use serde_json::json;
use sqlx::{FromRow, PgPool};
use std::collections::BTreeMap;

#[derive(FromRow)]
struct Reads {
    date: NaiveDate,
    finished: i64,
    pages: i64,
    stars: f64,
    rated: i64,
}

pub(super) async fn books(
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
    .persistent(*database::PREPARE)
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
    .persistent(*database::PREPARE)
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
