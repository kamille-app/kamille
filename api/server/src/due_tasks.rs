//! Today and Upcoming compare calendar days, never the task's due-time zone.
//! Only the first page includes overdue tasks. Later pages skip earlier dates.
use axum::{
    Extension, Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use chrono::{Days, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ApiError, User,
    database::PREPARE,
    mobile_day,
    mobile_tasks::{CHILD_COUNTS, COMMENT_COUNT, Match, TASK_COLUMNS},
    pagination::{invalid, param},
};

// Shared with overview. The project and section references alone do not
// establish ownership. These predicates apply to the next-page lookup too.
pub(crate) const OPEN_AND_DATED: &str = "
    t.user_id = $1 AND p.user_id = $1
    AND (t.section_id IS NULL OR EXISTS (
        SELECT 1 FROM task_sections s WHERE s.id = t.section_id AND s.user_id = $1))
    AND t.deleted_at IS NULL AND NOT t.checked AND t.due_date IS NOT NULL
    AND p.deleted_at IS NULL AND p.archived_at IS NULL";

pub(crate) const IN_DAY_ORDER: &str =
    "t.due_time ASC NULLS LAST, t.priority DESC, t.day_order, t.child_order";

async fn due(
    pool: &PgPool,
    owner: &str,
    from: Option<NaiveDate>,
    through: NaiveDate,
) -> Result<Vec<Match>, Response> {
    let sql = format!(
        "SELECT {TASK_COLUMNS}, p.name AS project_name, p.is_inbox,
                {COMMENT_COUNT} AS comment_count
           FROM tasks t JOIN task_projects p ON p.id = t.project_id
           {CHILD_COUNTS}
          WHERE {OPEN_AND_DATED}
            AND ($2::date IS NULL OR t.due_date >= $2) AND t.due_date <= $3
          ORDER BY t.due_date, {IN_DAY_ORDER}"
    );
    sqlx::query_as::<_, Match>(&sql)
        .bind(owner)
        .bind(from)
        .bind(through)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::mobile(e).into_response())
}

// Count every overdue task, but only read content and count children and
// comments for the first five. Both numbers come from the same snapshot.
pub(crate) async fn overdue_preview(
    pool: &PgPool,
    owner: &str,
    today: NaiveDate,
) -> Result<Value, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct PreviewRow {
        overdue_count: i64,
        #[sqlx(flatten)]
        task: Match,
    }

    let sql = format!(
        "WITH first_five AS (
             SELECT t.id, count(*) OVER () AS overdue_count
               FROM tasks t JOIN task_projects p ON p.id = t.project_id
              WHERE {OPEN_AND_DATED} AND t.due_date < $2
              ORDER BY t.due_date, {IN_DAY_ORDER}
              LIMIT 5
         )
         SELECT f.overdue_count, {TASK_COLUMNS}, p.name AS project_name, p.is_inbox,
                {COMMENT_COUNT} AS comment_count
           FROM first_five f
           JOIN tasks t ON t.id = f.id AND t.user_id = $1
           JOIN task_projects p ON p.id = t.project_id AND p.user_id = $1
           {CHILD_COUNTS}
          ORDER BY t.due_date, {IN_DAY_ORDER}"
    );
    let rows = sqlx::query_as::<_, PreviewRow>(&sql)
        .bind(owner)
        .bind(today)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await?;
    let count = rows.first().map_or(0, |r| r.overdue_count);
    let items: Vec<_> = rows.into_iter().map(|r| r.task.mobile_item()).collect();
    Ok(json!({"count": count, "items": items}))
}

pub(crate) async fn today<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, Response> {
    let (day, zone) = mobile_day::<DIRECT>(&pool, &user.id, param(&params, "timeZone")).await?;
    let mut overdue = Vec::new();
    let mut tasks = Vec::new();
    for task in due(&pool, &user.id, None, day).await? {
        if task.due_date == Some(day) {
            tasks.push(task.mobile_item());
        } else {
            overdue.push(task.mobile_item());
        }
    }
    Ok(
        Json(json!({"today": day, "timeZone": zone, "overdue": overdue, "tasks": tasks}))
            .into_response(),
    )
}

fn page_size(value: &str) -> Option<usize> {
    value.parse().ok().filter(|n| {
        value.len() <= 3 && value.bytes().all(|c| c.is_ascii_digit()) && (1..=60).contains(n)
    })
}

fn first_day(value: &str) -> Option<NaiveDate> {
    // Date.UTC interprets 00..99 as 1900..1999. Reserve the last year for
    // Upcoming's 60-day window so dates always remain four-digit years.
    value
        .parse::<NaiveDate>()
        .ok()
        .filter(|date| ("0100-01-01".."9999-01-01").contains(&value) && date.to_string() == value)
}

pub(crate) async fn upcoming<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, Response> {
    let (day, zone) = mobile_day::<DIRECT>(&pool, &user.id, param(&params, "timeZone")).await?;
    let mut issues = Vec::new();
    let count = page_size(param(&params, "days").unwrap_or("14"));
    if count.is_none() {
        issues.push(json!({"path": "days", "message": "days must be from 1 to 60"}));
    }
    let from = match param(&params, "from") {
        Some(value) => first_day(value),
        None => Some(day),
    };
    if from.is_none() {
        issues.push(json!({"path": "from", "message": "from must be a day such as 2026-12-22"}));
    }
    let (Some(count), Some(from)) = (count, from) else {
        return Err(invalid(issues));
    };
    if from < day {
        return Err(invalid(vec![
            json!({"path": "from", "message": "from must not be before today"}),
        ]));
    }

    let last = from + Days::new(count as u64 - 1);
    let mut overdue = Vec::new();
    let mut groups = vec![Vec::new(); count];
    for task in due(&pool, &user.id, (from != day).then_some(from), last).await? {
        let date = task.due_date.expect("dated tasks only");
        if date < from {
            overdue.push(task.mobile_item());
        } else {
            groups[(date - from).num_days() as usize].push(task.mobile_item());
        }
    }
    let days: Vec<Value> = groups
        .into_iter()
        .enumerate()
        .map(|(i, tasks)| json!({"date": from + Days::new(i as u64), "tasks": tasks}))
        .collect();

    let sql = format!(
        "SELECT min(t.due_date) FROM tasks t JOIN task_projects p ON p.id = t.project_id
          WHERE {OPEN_AND_DATED} AND t.due_date > $2"
    );
    let next = sqlx::query_scalar::<_, Option<NaiveDate>>(&sql)
        .bind(&user.id)
        .bind(last)
        .persistent(*PREPARE)
        .fetch_one(&pool)
        .await
        .map_err(|e| ApiError::mobile(e).into_response())?;
    Ok(
        Json(json!({"today": day, "timeZone": zone, "overdue": overdue,
        "days": days, "nextFrom": next}))
        .into_response(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_size_requires_one_to_three_ascii_digits_and_a_bounded_value() {
        assert_eq!(page_size("001"), Some(1));
        assert_eq!(page_size("60"), Some(60));
        for value in ["0", "61", "0002", "+2", "", "1.5", " 1"] {
            assert_eq!(page_size(value), None);
        }
    }

    #[test]
    fn upcoming_rejects_impossible_days_and_year_overflow() {
        for value in ["0099-01-01", "2026-02-29", "2030-2-01", "9999-01-01"] {
            assert_eq!(first_day(value), None);
        }
        assert!(first_day("2028-02-29").is_some());
        assert!(first_day("9998-12-31").is_some());
    }
}
