//! Mobile Home uses the current training week. Media loads separately.
use axum::{
    Extension, Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

use crate::{
    ApiError, User, database::PREPARE, due_tasks::overdue_preview, training_week::direct_week,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Home {
    week: Value,
    unread_notification_count: i64,
    overdue_tasks: Value,
    live_workout: Option<Value>,
}

pub(crate) async fn home(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    // Only timeZone is a Home parameter. The separate training-week endpoint
    // also supports a requested date.
    let (today, week) = match direct_week(&pool, &user.id, &params, false).await {
        Ok(value) => value,
        Err(response) => return Ok(response),
    };
    // The mobile view excludes blocked actors and Google Calendar. Home
    // needs the live heading only, never the notes or the workout document.
    let (unread_notification_count, live_workout) = sqlx::query_as(
        r#"SELECT (SELECT count(*) FROM public.kamille_api_mobile_unread WHERE user_id = $1),
                  (SELECT jsonb_build_object(
                      'id', id, 'title', title,
                      'startedAt', to_char(started_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
                   ) FROM fitness_live_workouts WHERE user_id = $1)"#,
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let overdue_tasks = overdue_preview(&pool, &user.id, today)
        .await
        .map_err(ApiError::mobile)?;

    Ok(Json(Home {
        week,
        unread_notification_count,
        overdue_tasks,
        live_workout,
    })
    .into_response())
}
