//! Cookie-authenticated fitness endpoints. Provider calls run on the existing
//! worker. No provider credentials or private command envelopes cross the edge.
use super::{
    Contract, Repeat, Writer,
    input::{Input, invalid},
};
use crate::{ApiError, User, database::PREPARE, js_trim, pagination::param, parse_uuid};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;
pub(super) mod details;
pub(super) mod effects;
mod exercise;
pub(super) mod live;
pub(super) mod progress;
mod routines;
mod workouts;

type Params = Vec<(String, String)>;
type Web = Result<Response, ApiError>;
pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(crate::fitness::routes())
        .route(
            "/api/fitness/page-data/routine",
            get(crate::fitness_details::routine_page),
        )
        .route("/api/fitness/routines", post(routines::save))
        .route(
            "/api/fitness/routines/{id}",
            patch(routines::save).delete(routines::remove),
        )
        .route("/api/fitness/routines/{id}/duplicate", post(routines::copy))
        .route("/api/fitness/workouts/{id}/routine", post(routines::copy))
        .route(
            "/api/fitness/progress",
            get(crate::body_checks::progress).post(progress::create),
        )
        .route("/api/fitness/progress/{id}", delete(progress::remove))
        .route(
            "/api/fitness/live",
            get(crate::live_workout::current).post(live::start),
        )
        .route(
            "/api/fitness/live/{id}",
            get(crate::live_workout::detail)
                .patch(live::save)
                .delete(workouts::remove),
        )
        .route("/api/fitness/live/{id}/finish", post(live::save))
        .route(
            "/api/fitness/exercises",
            get(effects::exercises).post(exercise::save),
        )
        .route(
            "/api/fitness/exercises/custom/{id}",
            patch(exercise::save).delete(exercise::remove),
        )
        .route("/api/fitness/exercises/search", get(effects::exercises))
        .route(
            "/api/fitness/workouts/{id}",
            get(details::workout)
                .patch(workouts::save)
                .delete(workouts::remove),
        )
        .route("/api/fitness/workouts", post(workouts::save))
        .route(
            "/api/fitness/workouts/{id}/refresh",
            post(effects::integration),
        )
        .route(
            "/api/fitness/workouts/{id}/hevy",
            post(effects::integration),
        )
}

fn writer(pool: Writer) -> Result<PgPool, ApiError> {
    pool.0.ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Fitness service unavailable",
    ))
}
// Every change here is one transaction, so a busy database saved nothing.
fn failed(error: sqlx::Error) -> ApiError {
    ApiError::database(error, "Could not complete workout request").repeat(Repeat::Safe)
}
fn bad() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request payload")
}

async fn timezone(pool: &PgPool, user: &str, requested: Option<&str>) -> Result<String, ApiError> {
    let stored = sqlx::query_scalar::<_, Option<String>>(
        "SELECT preferences->>'timezone' FROM user_preferences WHERE user_id=$1",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(failed)?
    .flatten();
    if let Some(zone) = crate::viewer_zone(pool, requested, stored.as_deref())
        .await
        .map_err(failed)?
    {
        return Ok(zone);
    }
    Ok(crate::viewer_zone(pool, None, stored.as_deref())
        .await
        .map_err(failed)?
        .unwrap_or_else(|| "UTC".into()))
}

fn operation(user: &User) -> Extension<crate::write_auth::VerifiedWrite> {
    Extension(crate::write_auth::VerifiedWrite {
        user_id: user.id.clone(),
        operation_id: Uuid::new_v4(),
    })
}
fn text(value: &Value, max: usize) -> Option<&str> {
    value
        .as_str()
        .map(js_trim)
        .filter(|s| s.encode_utf16().count() <= max)
}
fn array(v: Option<&Value>, max: usize) -> Option<&[Value]> {
    match v {
        None => Some(&[]),
        Some(v) => v.as_array().filter(|a| a.len() <= max).map(Vec::as_slice),
    }
}
pub(super) fn decimal(value: f64) -> Option<String> {
    if !value.is_finite() || !(0.0..100000.0).contains(&value) {
        return None;
    }
    let cents = super::nutrition_routes::fixed(value, 2);
    (cents < 10_000_000).then(|| format!("{}.{:02}", cents / 100, cents % 100))
}

fn missing_workout() -> ApiError {
    ApiError::not_found("Workout not found")
}
fn workout_db(error: sqlx::Error) -> ApiError {
    match error.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("K0004") => missing_workout(),
        Some("22023") => bad(),
        _ => failed(error),
    }
}
fn saved(update: bool, value: Value) -> Response {
    (
        if update || value["replayed"] == true {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        },
        Json(value),
    )
        .into_response()
}
fn field_error(key: &str, message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":"Check the highlighted fields.","fields":{(key):message}})),
    )
        .into_response()
}
