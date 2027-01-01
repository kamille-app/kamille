pub(super) mod todoist;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod whoop_days;
use super::{Contract, Repeat, Writer, input::Input};
use crate::{ApiError, User, database::PREPARE, pagination::param, training_week, weekly_goals};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Datelike, Days, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

type Search = Vec<(String, String)>;
type Web = Result<Response, ApiError>;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(crate::web_analytics::routes())
        .merge(crate::area_reads::routes())
        .route_layer(axum::middleware::from_fn(validate_chart))
        .route("/api/training-week", get(week).post(counter))
        .route("/api/weekly-goals", get(read).patch(change))
        .route("/api/fitness/summary", get(weekly_goals::summary))
        .route("/api/dashboard/media", get(media))
        .merge(crate::web_health::routes())
}

// As with the books and watching shelves, failure on one shelf must leave
// the others available. The dashboard needs at most three of each kind.
async fn media(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
) -> Web {
    let music = match &writer.0 {
        Some(writer) => kamille_music::dashboard_music(&pool, writer, &user.id)
            .await
            .map_err(|e| ApiError::database(e, "Failed to load music"))
            .unwrap_or(Value::Null),
        None => Value::Null,
    };
    crate::home_media::dashboard_with_music(&pool, &user.id, music).await
}

// The private chart handlers defer query validation to the caller.
async fn validate_chart(req: axum::extract::Request, next: Next) -> Response {
    let result = next.run(req).await;
    if result.status() == StatusCode::NO_CONTENT {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"Invalid request parameters"})),
        )
            .into_response();
    }
    result
}

fn unavailable() -> ApiError {
    ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "Dashboard unavailable")
}
fn invalid() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}

async fn week(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Search>,
) -> Web {
    let requested = param(&params, "week")
        .filter(|s| !s.is_empty())
        .map(crate::web_date)
        .transpose()
        .map_err(|s| ApiError::Web(StatusCode::BAD_REQUEST, s))?;
    let Some((today, mut result)) = training_week::load(
        &pool,
        &user.id,
        requested,
        param(&params, "timeZone")
            .map(crate::js_trim)
            .filter(|z| crate::zone_shape(z)),
        false,
    )
    .await
    .map_err(|e| ApiError::database(e, "Failed to load training week"))?
    else {
        return Err(unavailable());
    };
    let start = result["weekStart"]
        .as_str()
        .and_then(|v| v.parse::<NaiveDate>().ok())
        .ok_or_else(unavailable)?;
    let zone = result["timeZone"].as_str().ok_or_else(unavailable)?;
    let counters =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_api_week_counters($1,$2,$3)")
            .bind(&user.id)
            .bind(start)
            .bind(zone)
            .persistent(*PREPARE)
            .fetch_one(writer.0.as_ref().ok_or_else(unavailable)?)
            .await
            .map_err(|e| ApiError::database(e, "Failed to load dashboard counters"))?;
    if let Some(counts) = counters {
        let today = today.to_string();
        for day in result["days"].as_array_mut().ok_or_else(unavailable)? {
            let date = day["date"].as_str().ok_or_else(unavailable)?;
            if date <= today.as_str() {
                day["privateCounter"] = counts.get(date).cloned().unwrap_or_else(
                    || json!({"label":"Bowel movements","count":0,"lastTime":null}),
                );
            }
        }
    }
    Ok(Json(result).into_response())
}

async fn counter(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Web {
    let data = input.fields;
    if data.len() != 2 {
        return Err(invalid());
    }
    let action = data
        .get("action")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "log" | "undo"))
        .ok_or_else(invalid)?;
    let id = data
        .get("requestId")
        .and_then(Value::as_str)
        .filter(|s| crate::parse_uuid(s).is_some())
        .ok_or_else(invalid)?;
    let reply: Value =
        sqlx::query_scalar("SELECT public.kamille_api_write_dashboard_counter($1,$2,$3,$4)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(action)
            .bind(id)
            .persistent(*PREPARE)
            .fetch_one(writer.0.as_ref().ok_or_else(unavailable)?)
            .await
            // One statement, and the ID from the page logs an entry only once.
            .map_err(|e| {
                ApiError::database(e, "Failed to save dashboard counter").repeat(Repeat::Safe)
            })?;
    Ok(match reply["code"].as_str() {
        Some("not_found") => StatusCode::NOT_FOUND,
        Some("conflict") => StatusCode::CONFLICT,
        _ if reply["success"] == true => StatusCode::NO_CONTENT,
        _ => return Err(unavailable()),
    }
    .into_response())
}

async fn read(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Search>,
) -> Web {
    goals(&pool, &writer, &user, &params, None).await
}

async fn change(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Search>,
    input: Input<false>,
) -> Web {
    goals(
        &pool,
        &writer,
        &user,
        &params,
        Some(Value::Object(input.fields)),
    )
    .await
    // The same change again sets the same goal, also in Todoist.
    .map_err(|e| e.repeat(Repeat::Safe))
}

async fn goals(
    reader: &PgPool,
    writer: &Writer,
    user: &User,
    params: &[(String, String)],
    change: Option<Value>,
) -> Web {
    let linked = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM public.kamille_api_todoist WHERE user_id=$1)",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_one(reader)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load weekly goals"))?;
    if !linked && change.is_none() {
        return Ok(Json(
            weekly_goals::load(reader, user, params, false)
                .await?
                .ok_or_else(unavailable)?,
        )
        .into_response());
    }
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    if linked {
        return todoist::linked(reader, writer, user, params, change).await;
    }
    Ok(Json(local(reader, writer, user, params, change).await?).into_response())
}

async fn local(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    params: &[(String, String)],
    change: Option<Value>,
) -> Result<Value, ApiError> {
    if let Some(data) = change {
        save(reader, writer, user, params, data).await?
    }
    weekly_goals::load(reader, user, params, true)
        .await?
        .ok_or_else(unavailable)
}

async fn save(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    params: &[(String, String)],
    data: Value,
) -> Result<(), ApiError> {
    let failed = |e| ApiError::database(e, "Failed to change weekly goals");
    let stored = sqlx::query_scalar::<_, Option<String>>(
        "SELECT preferences->>'timezone' FROM public.user_preferences WHERE user_id=$1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(reader)
    .await
    .map_err(failed)?
    .flatten();
    let zone = crate::viewer_zone(reader, param(params, "timeZone"), stored.as_deref())
        .await
        .map_err(failed)?
        .ok_or_else(invalid)?;
    let day: NaiveDate = sqlx::query_scalar("SELECT (now() AT TIME ZONE $1)::date")
        .bind(zone)
        .persistent(*PREPARE)
        .fetch_one(reader)
        .await
        .map_err(failed)?;
    let monday = day - Days::new(day.weekday().num_days_from_monday().into());
    if data.as_object().unwrap().len() != 2 {
        return Err(invalid());
    }
    let goal = data["goal"].as_str();
    let target = data["target"].as_i64();
    let query = if let (Some("tasks"), Some(t @ 1..=10000)) = (goal, target) {
        sqlx::query_scalar("SELECT public.kamille_api_local_target($1,$2,$3,$4)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(monday)
            .bind(t as i32)
    } else {
        let valid = matches!(goal, Some("food" | "workouts")) && matches!(target, Some(1..=7))
            || matches!(goal, Some("tasks" | "food" | "workouts")) && data["on"].is_boolean()
            || data["paused"].is_boolean()
                && (data["week"] == monday.to_string()
                    || data["week"] == (monday - Days::new(7)).to_string());
        if !valid {
            return Err(invalid());
        }
        sqlx::query_scalar("SELECT public.kamille_api_write_weekly_goal($1,$2,$3,$4)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(monday)
            .bind(data)
    };
    let reply: Value = query
        .persistent(*PREPARE)
        .fetch_one(writer)
        .await
        .map_err(failed)?;
    if reply["success"] != true {
        return Err(unavailable());
    }
    Ok(())
}
