//! Token-client shelf counts and annual reading totals. No catalog or cover access.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use sqlx::{FromRow, PgPool};

use kamille_platform::{database, input::stats_year, reply::ApiError};
use kamille_shared::auth::User;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/books/counts", get(counts))
        .route("/api/v1/books/stats", get(stats))
}

// These five keys are shelf status names, including the underscores.
#[derive(FromRow, Serialize)]
struct Counts {
    reading: i32,
    want_to_read: i32,
    read: i32,
    paused: i32,
    did_not_finish: i32,
}

async fn counts(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Counts>, ApiError> {
    let counts = sqlx::query_as(
        "SELECT (count(*) FILTER (WHERE status = 'currently_reading'))::int AS reading,
                (count(*) FILTER (WHERE status = 'want_to_read'))::int AS want_to_read,
                (count(*) FILTER (WHERE status = 'read'))::int AS read,
                (count(*) FILTER (WHERE status = 'paused'))::int AS paused,
                (count(*) FILTER (WHERE status = 'did_not_finish'))::int AS did_not_finish
           FROM reading_entries
          WHERE user_id = $1 AND deleted_at IS NULL",
    )
    .bind(&user.id)
    .persistent(*database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(Json(counts))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    year: i32,
    finished_count: i64,
    started_count: i64,
    page_count: i64,
    average_rating: Option<f64>,
    reading_count: i64,
}

async fn stats(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let year = match stats_year(&pool, &user.id, &params).await {
        Ok(year) => year,
        Err(response) => return Ok(response),
    };

    // A reread contributes another finish, page count and rating. Start dates
    // are independent of finishes. The current shelf count is never year-bound.
    let mut totals = sqlx::query_as::<_, Stats>(
        "WITH sessions AS (
             SELECT s.started_on BETWEEN make_date($2, 1, 1) AND make_date($2, 12, 31) AS started,
                    s.finished_on BETWEEN make_date($2, 1, 1) AND make_date($2, 12, 31) AS finished,
                    b.page_count, e.rating
               FROM reading_entries e
               JOIN reading_sessions s ON s.entry_id = e.id AND s.user_id = e.user_id
               JOIN books b ON b.id = e.book_id
              WHERE e.user_id = $1 AND e.deleted_at IS NULL AND s.deleted_at IS NULL
         )
         SELECT $2::int AS year,
                count(*) FILTER (WHERE finished) AS finished_count,
                count(*) FILTER (WHERE started) AS started_count,
                coalesce(sum(page_count) FILTER (WHERE finished), 0) AS page_count,
                avg(rating::float8) FILTER (WHERE finished) AS average_rating,
                (SELECT count(*) FROM reading_entries
                  WHERE user_id = $1 AND deleted_at IS NULL
                    AND status = 'currently_reading') AS reading_count
           FROM sessions",
    )
    .bind(&user.id)
    .bind(year)
    .persistent(*database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    // Match averageOf in area-series.ts, including its floating-point rounding.
    totals.average_rating = totals.average_rating.map(|v| (v * 100.0).round() / 100.0);
    Ok(Json(totals).into_response())
}
