//! App fitness, health and training. Reads use the same scoped queries as
//! the website. Resolve explicit handoffs (e.g. signed progress photos) here.
use super::{Contract, Repeat, Writer, effects::AppInput, input::invalid};
use crate::{User, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::to_bytes,
    extract::{MatchedPath, Path, Request, State},
    http::{HeaderValue, Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;

mod changes;

pub(crate) async fn repair(writer: &PgPool, user: &str) {
    super::fitness::effects::link(writer, user).await
}

pub(crate) async fn whoop(reader: &PgPool, user: &str) -> Result<Value, crate::ApiError> {
    crate::mobile_settings::direct_connections(
        reader,
        user,
        super::app_connections::provider_headers(),
        None,
        &["whoop"],
    )
    .await?
    .into_iter()
    .next()
    .ok_or(crate::ApiError::Mobile)
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(crate::health_reads::routes())
        .merge(crate::mobile_fitness::routes())
        .merge(crate::training_reads::routes())
        .route("/api/v1/training-week", get(crate::training_week::mobile))
        .route(
            "/api/v1/fitness/body-check-ins",
            get(crate::body_checks::list),
        )
        .route(
            "/api/v1/fitness/body-check-ins/{id}",
            get(crate::body_checks::detail),
        )
        .route(
            "/api/v1/fitness/exercise-history",
            get(crate::exercise_reads::history),
        )
        .route(
            "/api/v1/fitness/exercises",
            get(crate::exercise_reads::mobile_list),
        )
        .route(
            "/api/v1/fitness/exercises/{id}",
            get(crate::exercise_reads::detail),
        )
        .route(
            "/api/v1/fitness/live-workout",
            get(crate::live_workout::mobile),
        )
        .route(
            "/api/v1/fitness/routines/{id}",
            get(crate::fitness_details::routine),
        )
        .route(
            "/api/v1/fitness/statistics",
            get(crate::activity_stats::stats::<true>),
        )
        .route("/api/v1/fitness/workouts", get(crate::workout_reads::list))
        .route(
            "/api/v1/fitness/workouts/{id}",
            get(super::fitness::details::mobile),
        )
        .route_layer(middleware::from_fn(complete_read))
        .route_layer(middleware::from_fn(super::reads::<true>))
        .route("/api/v1/fitness/connections", get(services))
        .route("/api/v1/fitness/connections/{service}/syncs", get(history))
        .merge(changes::routes())
}

fn problem(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}
fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}
fn failed() -> Response {
    Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR)
}
/// A failed step of a change, which still tells when the database was only busy.
fn lost(e: sqlx::Error) -> Response {
    crate::ApiError::mobile(e).into_response()
}

/// The reads that can answer 204 or need `NativeFitness`.
fn completes(path: &str) -> bool {
    matches!(
        path,
        "/api/v1/training-week"
            | "/api/v1/health/days"
            | "/api/v1/health/days/{date}"
            | "/api/v1/health/statistics"
            | "/api/v1/fitness/body-check-ins"
            | "/api/v1/fitness/body-check-ins/{id}"
            | "/api/v1/fitness/exercises"
            | "/api/v1/fitness/exercises/{id}"
            | "/api/v1/fitness/live-workout"
            | "/api/v1/fitness/records"
    )
}

async fn complete_read(
    Extension(writer): Extension<Writer>,
    route: MatchedPath,
    mut req: Request,
    next: Next,
) -> Response {
    if !completes(route.as_str()) {
        return next.run(req).await;
    }
    if std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
        let Some(db) = writer.0 else {
            return unavailable();
        };
        req.extensions_mut()
            .insert(crate::exercise_reads::NativeFitness(db));
        return next.run(req).await;
    }
    let response = next.run(req).await;
    if response.status() == StatusCode::NO_CONTENT {
        return unavailable();
    }
    response
}

async fn history(
    state: State<PgPool>,
    user: Extension<User>,
    Path(service): Path<String>,
    params: axum::extract::Query<Vec<(String, String)>>,
) -> Result<Response, crate::ApiError> {
    if !matches!(service.as_str(), "hevy" | "strava" | "whoop") {
        return Ok(crate::not_found("There is no such connection."));
    }
    crate::sync_history::service_history(state, user, params, &service).await
}

async fn services(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
) -> Result<Response, crate::ApiError> {
    let Some(writer) = writer else {
        return Ok(unavailable());
    };
    let rows = crate::mobile_settings::direct_connections(
        &pool,
        &user.id,
        super::app_connections::provider_headers(),
        Some(&writer),
        &["hevy", "whoop", "strava"],
    )
    .await?;
    let items = ["hevy", "strava", "whoop"]
        .into_iter()
        .filter_map(|s| rows.iter().find(|v| v["service"] == s))
        .collect::<Vec<_>>();
    Ok(Json(json!({"items":items,"nextCursor":null})).into_response())
}
