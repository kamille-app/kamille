//! Token-client shelf totals and annual stats from stored watches only.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    response::Response,
    routing::get,
};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

use crate::{ApiError, User, stats_period::stats_year, watching};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/watching/counts", get(counts))
        .route("/api/v1/watching/stats", get(stats))
}

async fn counts(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let counts = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'movie', jsonb_build_object(
                'watchlist', count(*) FILTER (WHERE kind = 'movie' AND status = 'watchlist'),
                'watched', count(*) FILTER (WHERE kind = 'movie' AND status = 'watched')
            ),
            'tv', jsonb_build_object(
                'watchlist', count(*) FILTER (WHERE kind = 'tv' AND status = 'watchlist'),
                'watching', count(*) FILTER (WHERE kind = 'tv' AND status = 'watching'),
                'finished', count(*) FILTER (WHERE kind = 'tv' AND status = 'finished'),
                'paused', count(*) FILTER (WHERE kind = 'tv' AND status = 'paused'),
                'dropped', count(*) FILTER (WHERE kind = 'tv' AND status = 'dropped')
            )
        )
        FROM watch_entries WHERE user_id = $1 AND deleted_at IS NULL",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(Json(counts))
}

#[derive(Serialize)]
struct Bucket {
    rating: f64,
    count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    year: i32,
    movie_count: i64,
    episode_count: i64,
    watched_minutes: i64,
    average_rating: Option<f64>,
    rating_count: i64,
    ratings: Vec<Bucket>,
}

async fn stats(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    use axum::response::IntoResponse;

    let year = match stats_year(&pool, &user.id, &params).await {
        Ok(year) => year,
        Err(response) => return Ok(response),
    };
    let totals = watching::year_totals(&pool, &user.id, year)
        .await
        .map_err(ApiError::mobile)?;
    let (rating_count, average) = totals.rating_summary();
    // The web mean is rounded on the 1–10 scale first. v1 then converts it to stars.
    let stats = Stats {
        year,
        movie_count: totals.films_watched,
        episode_count: totals.episodes_watched,
        watched_minutes: totals.minutes_watched,
        average_rating: average.map(|v| (v / 2.0 * 100.0).round() / 100.0),
        rating_count,
        ratings: (1..=10)
            .map(|rating| Bucket {
                rating: f64::from(rating) / 2.0,
                count: totals.distribution.get(&rating).copied().unwrap_or(0),
            })
            .collect(),
    };
    Ok(Json(stats).into_response())
}
