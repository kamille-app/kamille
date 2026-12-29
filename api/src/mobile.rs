//! Token-authenticated reads. The v1 fitness and bell contracts differ from the web routes.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;

use crate::{ApiError, User};

pub(crate) fn not_found(message: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error": {"code": "not_found", "message": message}})),
    )
        .into_response()
}

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/fitness/preferences", get(fitness_preferences))
        .route("/api/v1/notifications/unread-count", get(unread_count))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FitnessPreferences {
    default_rest_seconds: i32,
    send_workouts_to_hevy: Option<bool>,
}

impl FitnessPreferences {
    fn from_saved(rest: Option<i32>, send_workouts_to_hevy: Option<bool>) -> Self {
        Self {
            default_rest_seconds: rest.filter(|s| (15..=900).contains(s)).unwrap_or(120),
            send_workouts_to_hevy,
        }
    }
}

pub(crate) async fn fitness_preferences(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<FitnessPreferences>, ApiError> {
    fitness_preferences_of(&pool, &user.id)
        .await
        .map(Json)
        .map_err(ApiError::mobile)
}

pub(crate) async fn fitness_preferences_of(
    pool: &PgPool,
    user: &str,
) -> Result<FitnessPreferences, sqlx::Error> {
    // Each field can be independently absent. A missing connection yields
    // null, while an existing connection defaults to sending workouts.
    let (rest, hevy) = sqlx::query_as(
        "SELECT (SELECT fitness_rest_seconds FROM user_preferences WHERE user_id = $1),
                (SELECT send_workouts FROM public.kamille_api_mobile_hevy WHERE user_id = $1)",
    )
    .bind(user)
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await?;
    Ok(FitnessPreferences::from_saved(rest, hevy))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UnreadCount {
    unread_count: i32,
}

pub(crate) async fn unread_count(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<UnreadCount>, ApiError> {
    // The mobile view filters blocked actors and Google Calendar messages.
    let unread_count = sqlx::query_scalar(
        "SELECT count(*)::int FROM public.kamille_api_mobile_unread WHERE user_id = $1",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(Json(UnreadCount { unread_count }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mobile_preferences_distinguish_disconnected_and_disabled() {
        let saved = FitnessPreferences::from_saved;
        assert_eq!(
            json!(saved(None, None)),
            json!({
                "defaultRestSeconds": 120, "sendWorkoutsToHevy": null
            })
        );
        assert_eq!(
            json!(saved(Some(15), Some(false))),
            json!({
                "defaultRestSeconds": 15, "sendWorkoutsToHevy": false
            })
        );
        assert_eq!(saved(Some(900), Some(true)).default_rest_seconds, 900);
        assert_eq!(saved(Some(901), None).default_rest_seconds, 120);
        assert_eq!(saved(Some(14), None).default_rest_seconds, 120);
    }
}
