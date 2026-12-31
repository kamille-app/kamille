//! Mobile Home uses the current training week. Media loads separately.
use axum::{
    Extension, Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

use crate::{
    ApiError, User, database::PREPARE, due_tasks::overdue_preview, pagination::param,
    training_week::mobile_week,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Home {
    week: Value,
    unread_notification_count: i64,
    overdue_tasks: Value,
    live_workout: Option<Value>,
}

pub(crate) async fn home<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    // Only timeZone is a Home parameter. The separate training-week endpoint
    // also supports a requested date. Keep any handoff whole.
    let (today, week) = if DIRECT {
        match crate::training_week::direct_week(&pool, &user.id, &params, false).await {
            Ok(value) => value,
            Err(response) => return Ok(response),
        }
    } else {
        let Some((today, week)) = mobile_week(&pool, &user.id, None, param(&params, "timeZone"))
            .await
            .map_err(ApiError::mobile)?
        else {
            return Ok(StatusCode::NO_CONTENT.into_response());
        };

        (today, week)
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, routing::get};

        Router::new().route("/api/v1/home", get(home::<false>))
    }

    #[tokio::test]
    async fn defers_unvalidated_zones_before_reading_any_home_data() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(User {
            id: "test-user".into(),
        }));
        for query in ["timeZone=", "timeZone=%20UTC", "timeZone=%00&timeZone=UTC"] {
            let request = Request::get(format!("/api/v1/home?{query}"))
                .body(Body::empty())
                .unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();
            assert_eq!(reply.status(), StatusCode::NO_CONTENT);
        }
    }
}
