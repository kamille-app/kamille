use super::super::{Bucket, Limits};
use super::*;
use crate::{pagination::param, weekly_goals};
use axum::extract::Query;
use chrono::NaiveDate;
use std::sync::Arc;

fn failure(code: &str) -> ApiError {
    match code {
        "hidden" => missing(),
        "disconnected" => ApiError::Web(StatusCode::NOT_FOUND, "Connect Google Calendar first"),
        "unknown_calendar" => ApiError::Web(StatusCode::BAD_REQUEST, "Unknown calendar"),
        _ => unavailable(),
    }
}
async fn page(
    pool: &PgPool,
    user: &str,
    range: Option<(NaiveDate, NaiveDate, String)>,
) -> Result<Value, ApiError> {
    let result: Value = sqlx::query_scalar("SELECT public.kamille_api_calendar_page($1,$2,$3,$4)")
        .bind(user)
        .bind(range.as_ref().map(|p| p.0))
        .bind(range.as_ref().map(|p| p.1))
        .bind(range.map(|p| p.2))
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(db)?;
    if let Some(code) = result["code"].as_str() {
        return Err(failure(code));
    }
    Ok(result)
}
pub(super) async fn events(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    visible(&pool, &user.id, "google-calendar").await?;
    let date = |k: &str| {
        param(&params, k)
            .filter(|s| s.len() == 10)
            .and_then(|s| s.parse::<NaiveDate>().ok())
            .ok_or(ApiError::Web(
                StatusCode::BAD_REQUEST,
                "from and to must be dates, such as 2026-12-21",
            ))
    };
    let (from, to) = (date("from")?, date("to")?);
    if to < from {
        return Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "from must not be after to",
        ));
    }
    if (to - from).num_days() > 70 {
        return Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Ask for at most 71 days",
        ));
    }
    let stored = sqlx::query_scalar::<_, Option<String>>(
        "SELECT preferences->>'timezone' FROM public.user_preferences WHERE user_id=$1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(db)?
    .flatten();
    let zone = match weekly_goals::viewer_zone(&pool, param(&params, "tz"), stored.as_deref())
        .await
        .map_err(db)?
    {
        Some(tz) => tz,
        None => weekly_goals::viewer_zone(&pool, None, stored.as_deref())
            .await
            .map_err(db)?
            .unwrap_or_else(|| "UTC".into()),
    };
    Ok(Json(
        page(
            writer.0.as_ref().ok_or_else(unavailable)?,
            &user.id,
            Some((from, to, zone)),
        )
        .await?,
    ))
}
pub(super) async fn list(
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(
        page(writer.0.as_ref().ok_or_else(unavailable)?, &user.id, None).await?,
    ))
}
pub(super) async fn select(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Extension(limits): Extension<Arc<Limits>>,
    req: Request,
) -> Result<Json<Value>, ApiError> {
    visible(&pool, &user.id, "google-calendar").await?;
    let body = to_bytes(req.into_body(), crate::calendar_selection::LIMIT)
        .await
        .map_err(|_| invalid())?;
    let ids = crate::calendar_selection::selection(&body).ok_or_else(invalid)?;
    let pool = writer.0.as_ref().ok_or_else(unavailable)?;
    let receipt: Value = sqlx::query_scalar("SELECT public.kamille_api_select_calendars($1,$2,$3)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(ids)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(db)?;
    if let Some(code) = receipt["code"].as_str() {
        return Err(failure(code));
    }
    let mut result = page(pool, &user.id, None).await?;
    let deferred = receipt["needsSync"] == true
        && (limits.hit(Bucket::Calendar(user.id.clone())).is_some()
            || !provider_job(pool, &user.id, "google-calendar", "calendar", None)
                .await
                .is_ok_and(|v| v["result"] == "ok"));
    result["syncError"] = json!(deferred.then_some("Kamille tries again within 15 minutes."));
    Ok(Json(result))
}
