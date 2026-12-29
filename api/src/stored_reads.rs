use axum::{
    Extension, Json, Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Days, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{ApiError, User, database::PREPARE};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/streak", get(streak))
        .route("/api/integrations/strava/stored", get(stored_strava))
}

pub(crate) async fn stored_strava(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    // The disconnect dialog includes both kinds of tombstone. Photo links
    // count separately, without reading the files, their keys or provider URLs.
    let (activities, deleted, photos) = sqlx::query_as::<_, (i64, i64, i64)>(
        "SELECT count(*),
                count(*) FILTER (WHERE deleted_at IS NOT NULL OR status = 'deleted'),
                (SELECT count(*) FROM strava_activity_photos WHERE user_id = $1)
           FROM activities
          WHERE user_id = $1 AND provider_slug = 'strava'",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to count Strava data"))?;
    Ok(Json(
        json!({"activities": activities, "deleted": deleted, "photos": photos}),
    ))
}

async fn streak(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // Missing preference means UTC. Leave aliases, unfamiliar names and
    // offsets to Bun's Intl validation instead of guessing the calendar day.
    let (today, days) = sqlx::query_as::<_, (Option<NaiveDate>, Vec<NaiveDate>)>(
        "WITH account AS (
             SELECT coalesce((SELECT preferences ->> 'timezone' FROM user_preferences
                              WHERE user_id = $1), 'UTC') AS zone
         )
         SELECT CASE WHEN upper(zone) = 'UTC' THEN (now() AT TIME ZONE 'UTC')::date
                     WHEN zone ~* '^(Africa|America|Antarctica|Arctic|Asia|Atlantic|Australia|Europe|Indian|Pacific|Etc)/'
                     THEN (SELECT (now() AT TIME ZONE z.name)::date FROM pg_timezone_names z
                           WHERE lower(z.name) = lower(zone) LIMIT 1)
                END,
                ARRAY(SELECT day FROM streak_days WHERE user_id = $1 ORDER BY day)
           FROM account",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load the streak"))?;
    let Some(today) = today else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok((
        [(header::CONTENT_TYPE, "application/json;charset=utf-8")],
        Json(streak_from(today, &days)),
    )
        .into_response())
}

// Each day appears once, in ascending order. The history window applies
// only to the calendar, not to the lifetime counts.
pub(crate) fn streak_from(today: NaiveDate, days: &[NaiveDate]) -> Value {
    let mut previous: Option<NaiveDate> = None;
    let mut length = 0;
    let mut longest = 0;
    for &day in days {
        length = if previous.and_then(|d| d.succ_opt()) == Some(day) {
            length + 1
        } else {
            1
        };
        longest = longest.max(length);
        previous = Some(day);
    }
    // A flight west can put the latest saved day ahead of the local clock.
    let done = previous.is_some_and(|last| last >= today);
    let alive = done || previous == today.pred_opt();
    let ended = previous
        .filter(|_| !alive)
        .map(|on| json!({"length": length, "on": on}));
    let start = days.partition_point(|&day| day <= today - Days::new(366));
    json!({
        "today": today, "done": done, "current": if alive { length } else { 0 },
        "longest": longest, "total": days.len(), "ended": ended, "days": &days[start..]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_day_and_travel_keep_the_run_alive() {
        let today = NaiveDate::from_ymd_opt(2024, 3, 1).unwrap();
        let days = [-2, -1, 0, 1].map(|n| today + chrono::Duration::days(n));
        let yesterday = streak_from(today, &days[..2]);
        assert_eq!(yesterday["current"], 2);
        assert_eq!(yesterday["done"], false);
        let travel = streak_from(today, &days);
        assert_eq!(travel["current"], 4);
        assert_eq!(travel["done"], true);
    }

    #[test]
    fn oldest_visible_day_does_not_reset_the_record() {
        let today = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        let days = [367, 366, 365, 2].map(|n| today - Days::new(n));
        assert_eq!(
            streak_from(today, &days),
            json!({
                "today": today, "done": false, "current": 0, "longest": 3,
                "total": 4, "ended": {"length": 1, "on": days[3]}, "days": &days[2..]
            })
        );
    }
}
