//! The time zone and day of a request, or the answer that says what is wrong.
use crate::{
    database::Error,
    reply::{ApiError, invalid},
    zones,
};
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use kamille_shared::pagination::param;
use serde_json::json;
use sqlx::PgPool;

fn failed(error: Error) -> Response {
    ApiError::mobile(error).into_response()
}
fn unknown() -> Response {
    invalid(vec![
        json!({"path":"timeZone","message":"timeZone must be a name such as Europe/Oslo"}),
    ])
}

/// The day it is for an account now, for a route of the website.
pub async fn account_day(pool: &PgPool, user: &str) -> Result<NaiveDate, ApiError> {
    zones::account_day(pool, user)
        .await
        .map_err(|e| ApiError::database(e, "Could not determine the account day"))
}

pub async fn app_zone(
    pool: &PgPool,
    user: &str,
    params: &[(String, String)],
) -> Result<String, Response> {
    let zone = zones::app_zone(pool, user, param(params, "timeZone")).await;
    zone.map_err(failed)?.ok_or_else(unknown)
}

pub async fn day_for(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<(NaiveDate, String), Response> {
    let day = zones::day_for(pool, user, requested).await;
    day.map_err(failed)?
        .ok_or_else(|| StatusCode::NO_CONTENT.into_response())
}

pub async fn mobile_day(
    pool: &PgPool,
    user: &str,
    requested: Option<&str>,
) -> Result<(NaiveDate, String), Response> {
    let day = zones::mobile_day(pool, user, requested).await;
    day.map_err(failed)?.ok_or_else(unknown)
}
