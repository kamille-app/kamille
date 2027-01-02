//! Mobile Whoop data is visible only to the owner. A day is the one the person
//! woke up on. It shows the last cycle that has a value, whereas Recovery
//! statistics include every cycle.
use crate::{
    core::whoop::{decode, encode, statistics},
    outbound::whoop,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDate;
use kamille_platform::{
    contract::{Contract, Repeat},
    database::Error,
    input::stats_range,
    reply::{ApiError, invalid},
};
use kamille_shared::{auth::User, pagination::param};
use serde_json::{Value, json};
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/health/days", get(list))
        .route("/api/v1/health/days/{date}", get(detail))
        .route("/api/v1/health/statistics", get(period))
}

/// A repeat is always safe: these routes only read.
fn failure(error: Error) -> ApiError {
    ApiError::mobile(error).repeat(Repeat::Safe)
}

async fn connection(pool: &PgPool, user: &str) -> Result<Value, ApiError> {
    let connection = whoop::connection(pool, user).await.map_err(failure)?;
    connection.ok_or(ApiError::Mobile)
}

async fn list(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = vec![];
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let before = cursor.and_then(decode);
    if cursor.is_some() && before.is_none() {
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };
    let connection = connection(&pool, &user.id).await?;
    let rows = whoop::days(&pool, &user.id, None, before, limit as i64 + 1).await;
    let mut rows = rows.map_err(failure)?;
    let next = (rows.len() > limit).then(|| encode(rows[limit - 1].local_date));
    rows.truncate(limit);
    let items: Vec<_> = rows.iter().map(|row| row.present(false)).collect();
    Ok(Json(json!({"connection":connection,"items":items,"nextCursor":next})).into_response())
}

async fn detail(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(date) = raw.parse::<NaiveDate>().ok().filter(|date| {
        ("1900-01-01"..="2100-12-31").contains(&raw.as_str()) && date.to_string() == raw
    }) else {
        return Ok(invalid(vec![
            json!({"path":"date","message":"date must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31"}),
        ]));
    };
    let connection = connection(&pool, &user.id).await?;
    let rows = whoop::days(&pool, &user.id, Some(date), date.succ_opt(), 1).await;
    let rows = rows.map_err(failure)?;
    let day = rows.first().map(|row| row.present(true));
    Ok(Json(json!({"connection":connection,"day":day})).into_response())
}

async fn period(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let range = match stats_range(&pool, &user.id, &params).await {
        Ok(range) => range,
        Err(response) => return Ok(Contract::App.repeat(response, Repeat::Safe)),
    };
    let connection = connection(&pool, &user.id).await?;
    let rows = whoop::recoveries(&pool, &user.id, range.start(), range.to).await;
    Ok(Json(statistics(&range, &rows.map_err(failure)?, connection)).into_response())
}
