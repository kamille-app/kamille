//! The shelf and the reading history in numbers, without the catalogue or a cover. The chart
//! uses the calendar days of the reading history, and the saved time zone only when the request
//! has no last day.
use super::{Params, failure};
use crate::{
    core::statistics::{Counts, chart},
    outbound::statistics,
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use kamille_platform::{
    contract::{Contract, Repeat},
    input::{stats_range, stats_year},
    reply::ApiError,
};
use kamille_shared::auth::User;
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/books/counts", get(counts))
        .route("/api/v1/books/stats", get(stats))
        .route("/api/v1/books/statistics", get(books))
}

/// A wrong period, or a day of the account that could not be read.
fn refused(response: Response) -> Response {
    Contract::App.repeat(response, Repeat::Safe)
}

async fn counts(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Counts>, ApiError> {
    let counts = statistics::counts(&pool, &user.id).await;
    Ok(Json(counts.map_err(failure)?))
}

async fn stats(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let year = match stats_year(&pool, &user.id, &params).await {
        Ok(year) => year,
        Err(response) => return Ok(refused(response)),
    };
    let totals = statistics::year(&pool, &user.id, year).await;
    Ok(Json(totals.map_err(failure)?.rounded()).into_response())
}

async fn books(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let range = match stats_range(&pool, &user.id, &params).await {
        Ok(range) => range,
        Err(response) => return Ok(refused(response)),
    };
    let begun = statistics::begun(&pool, &user.id, &range).await;
    let begun = begun.map_err(failure)?;
    let intervals = statistics::intervals(&pool, &user.id, &range).await;
    let intervals = intervals.map_err(failure)?;
    Ok(Json(chart(&range, &begun, intervals)).into_response())
}
