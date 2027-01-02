//! The app's chart of finished tasks.
use std::collections::BTreeMap;

use axum::{
    Extension, Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ApiError, User,
    chart_period::{self, Period},
    database::PREPARE,
};

pub(crate) async fn stats(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let period = match chart_period::read(&pool, &user, &params, Vec::new(), None, true).await? {
        Ok(period) => period,
        Err(refused) => return Ok(refused),
    };
    let mut body = tasks(&pool, &user.id, &period)
        .await
        .map_err(ApiError::mobile)?;
    period.name(&mut body);
    Ok(Json(body).into_response())
}

async fn tasks(pool: &PgPool, owner: &str, p: &Period<'_>) -> Result<Value, sqlx::Error> {
    let rows = sqlx::query_as::<_, (Option<NaiveDate>, Option<String>, i64, i64)>(
        "WITH completions AS (
            SELECT ((c.completed_at AT TIME ZONE 'UTC') AT TIME ZONE $4)::date AS day,
                   CASE WHEN p.is_inbox THEN 'Inbox' ELSE coalesce(p.name,'No project') END AS project,
                   c.closed
            FROM task_completions c
            JOIN tasks t ON t.id=c.task_id AND t.user_id=c.user_id
            LEFT JOIN task_projects p ON p.id=t.project_id AND p.user_id=t.user_id
            WHERE c.user_id=$1 AND c.undone_at IS NULL AND c.parent_completion_id IS NULL
              AND t.deleted_at IS NULL AND c.completed_at BETWEEN $2 AND $3
        )
        SELECT day, project, count(*), count(*) FILTER (WHERE NOT closed)
        FROM completions GROUP BY GROUPING SETS ((day),(project))
        ORDER BY day, count(*) DESC, project"
    ).bind(owner).bind(p.from).bind(p.to).bind(&p.zone)
    .persistent(*PREPARE).fetch_all(pool).await?;

    let mut buckets = BTreeMap::<NaiveDate, i64>::new();
    let mut projects = Vec::new();
    let (mut completed, mut recurring, mut active, mut best) = (0, 0, 0, 0);
    let mut first = p.calendar.from;
    for (day, project, count, repeating) in rows {
        if let Some(date) = day {
            first.get_or_insert(date);
            completed += count;
            recurring += repeating;
            active += 1;
            best = best.max(count);
            *buckets.entry(p.calendar.align(date)).or_default() += count;
        } else if projects.len() < 8 {
            projects.push(json!({"name":project,"completedCount":count}));
        }
    }
    let span = first.map_or(0, |d| (p.calendar.to - d).num_days() + 1);
    let average = if span > 0 {
        (completed as f64 / span as f64 * 10.0).round() / 10.0
    } else {
        0.0
    };
    let series: Vec<_> = p
        .dates(&buckets)
        .into_iter()
        .map(|date| {
            let count = buckets.get(&date).copied().unwrap_or_default();
            json!({"date":date,"completedCount":count})
        })
        .collect();
    Ok(json!({
        "totals":{"completedCount":completed,"averagePerDay":average,"activeDayCount":active,
                  "bestDayCount":best,"recurringCount":recurring},
        "series":series,"topProjects":projects
    }))
}
