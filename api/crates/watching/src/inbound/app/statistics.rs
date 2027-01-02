//! The shelf and the diary in numbers, from stored watches only. The chart uses the calendar
//! days of the diary, and the saved time zone only when the request has no last day.
use super::{Params, failure};
use crate::{core::statistics::chart, outbound::statistics};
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
use serde_json::Value;
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/watching/counts", get(counts))
        .route("/api/v1/watching/stats", get(stats))
        .route("/api/v1/watching/statistics", get(watching))
}

/// A wrong period, or a day of the account that could not be read.
fn refused(response: Response) -> Response {
    Contract::App.repeat(response, Repeat::Safe)
}

async fn counts(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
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
    let totals = statistics::year_totals(&pool, &user.id, year)
        .await
        .map_err(failure)?;
    Ok(Json(totals.stars(year)).into_response())
}

async fn watching(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let range = match stats_range(&pool, &user.id, &params).await {
        Ok(range) => range,
        Err(response) => return Ok(refused(response)),
    };
    let rows = statistics::watches(&pool, &user.id, &range)
        .await
        .map_err(failure)?;
    Ok(Json(chart(&range, rows)).into_response())
}
