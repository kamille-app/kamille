//! Completion snapshots. Only the iPhone list is cursor-paginated.
use std::sync::LazyLock;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use regex::Regex;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    mobile::not_found,
    pagination::{decode_cursor, encode_cursor, invalid, param},
    parse_uuid,
};

const LIST: &str = "task-completions";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/completions", get(web))
        .route("/api/v1/tasks/completions", get(mobile))
}

#[derive(FromRow)]
pub(crate) struct Completion {
    id: Uuid,
    task_id: Uuid,
    project_id: Uuid,
    content: String,
    completed_at: String,
    at: String,
    due_date: Option<NaiveDate>,
    due_time: Option<String>,
    due_string: Option<String>,
    next_due_date: Option<NaiveDate>,
    next_due_time: Option<String>,
    closed: bool,
    source: String,
    can_undo: bool,
}

impl Completion {
    pub(crate) fn present(self, mobile: bool) -> Value {
        let due = self.due_date.map(|date| {
            let mut due = json!({"date": date, "time": self.due_time});
            if !mobile {
                due["string"] = json!(self.due_string);
            }
            due
        });
        let next_due = self
            .next_due_date
            .map(|date| json!({"date": date, "time": self.next_due_time}));
        let mut item = json!({
            "id": self.id, "taskId": self.task_id, "projectId": self.project_id,
            "completedAt": self.completed_at, "due": due, "nextDue": next_due,
            "canUndo": self.can_undo,
        });
        if mobile {
            item["title"] = json!(self.content);
            item["isNextDuePending"] = json!(
                !self.closed
                    && self.due_date.is_some()
                    && self.due_date == self.next_due_date
                    && self.due_time == self.next_due_time
            );
        } else {
            item["content"] = json!(self.content);
            item["closed"] = json!(self.closed);
            item["source"] = json!(self.source);
        }
        item
    }
}

struct Filters {
    task: Option<Uuid>,
    project: Option<Uuid>,
    since: Option<NaiveDateTime>,
    until: Option<NaiveDateTime>,
    after: Option<(String, Uuid)>,
    limit: usize,
}

async fn load(
    pool: &PgPool,
    user: &str,
    filters: Filters,
    mobile: bool,
) -> Result<Vec<Completion>, sqlx::Error> {
    let (at, id) = filters.after.unzip();
    // The latest active occurrence determines canUndo even outside this page
    // or date range. Keep PostgreSQL's exact timestamp text for cursor seeks.
    sqlx::query_as::<_, Completion>(
        r#"SELECT c.id, c.task_id, t.project_id, c.content,
                  to_char(c.completed_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS completed_at,
                  c.completed_at::text AS at,
                  c.due_date, left(c.due_time::text, 5) AS due_time, c.due_string,
                  c.next_due_date, left(c.next_due_time::text, 5) AS next_due_time,
                  c.closed, c.source,
                  c.id = (SELECT latest.id FROM task_completions latest
                           WHERE latest.user_id = c.user_id AND latest.task_id = c.task_id
                             AND latest.undone_at IS NULL
                           ORDER BY latest.completed_at DESC, latest.created_at DESC
                           LIMIT 1) AS can_undo
             FROM task_completions c
             JOIN tasks t ON t.id = c.task_id AND t.user_id = c.user_id
             JOIN task_projects p ON p.id = t.project_id AND p.user_id = t.user_id
            WHERE c.user_id = $1 AND c.undone_at IS NULL AND t.deleted_at IS NULL
              AND ($2::uuid IS NULL OR c.task_id = $2)
              AND ($3::uuid IS NULL OR t.project_id = $3)
              AND ($4::timestamp IS NULL OR c.completed_at >= $4)
              AND ($5::timestamp IS NULL OR c.completed_at < $5)
              AND ($6::text IS NULL OR (c.completed_at, c.id) < ($6::text::timestamp, $7::uuid))
            ORDER BY c.completed_at DESC,
                     CASE WHEN $8 THEN c.id END DESC,
                     CASE WHEN NOT $8 THEN c.created_at END DESC
            LIMIT $9"#,
    )
    .bind(user)
    .bind(filters.task)
    .bind(filters.project)
    .bind(filters.since)
    .bind(filters.until)
    .bind(at)
    .bind(id)
    .bind(mobile)
    .bind(filters.limit as i64)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
}

// timeParam accepts up to six fractional digits, but JS Date drops everything
// below a millisecond. This truncation does not apply to the cursor.
fn utc_time(raw: &str) -> Option<NaiveDateTime> {
    static UTC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-5][0-9](\.[0-9]{1,6})?Z$")
            .unwrap()
    });
    if raw.starts_with("0000") || !UTC.is_match(raw) {
        return None;
    }
    let at = NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.fZ").ok()?;
    at.with_nanosecond(at.nanosecond() / 1_000_000 * 1_000_000)
}

fn digits(raw: &str) -> Option<usize> {
    if raw.len() > 3 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

// The website validates with ArkType before forwarding. Empty fields are
// absent, missing UUIDs yield an empty list, and the limit is clamped.
fn web_filters(params: &[(String, String)]) -> Option<Filters> {
    let value = |key| param(params, key).filter(|s| !s.is_empty());
    fn optional<T>(raw: Option<&str>, parse: fn(&str) -> Option<T>) -> Option<Option<T>> {
        match raw {
            Some(raw) => parse(raw).map(Some),
            None => Some(None),
        }
    }
    Some(Filters {
        task: optional(value("taskId"), parse_uuid)?,
        project: optional(value("projectId"), parse_uuid)?,
        since: optional(value("since"), utc_time)?,
        until: optional(value("until"), utc_time)?,
        after: None,
        limit: digits(value("limit").unwrap_or("50"))?.clamp(1, 200),
    })
}

pub(crate) async fn web(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    let filters = web_filters(&params).ok_or(ApiError::Web(
        StatusCode::BAD_REQUEST,
        "Invalid request payload",
    ))?;
    let rows = load(&pool, &user.id, filters, false)
        .await
        .map_err(|e| ApiError::database(e, "Failed to list completions"))?;
    let entries: Vec<_> = rows.into_iter().map(|row| row.present(false)).collect();
    Ok(Json(json!({"completions": entries})))
}

pub(crate) async fn mobile(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let limit = digits(param(&params, "limit").unwrap_or("20")).filter(|n| (1..=100).contains(n));
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let after = cursor.and_then(|raw| decode_cursor(LIST, raw));
    if cursor.is_some() && after.is_none() {
        issues.push(
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list"}),
        );
    }
    let mut time = |key: &str| {
        let raw = param(&params, key)?;
        let parsed = utc_time(raw);
        if parsed.is_none() {
            issues.push(json!({
                "path": key,
                "message": format!("{key} must be a UTC time such as 2026-12-01T00:00:00.000Z")
            }));
        }
        parsed
    };
    let since = time("since");
    let until = time("until");
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };

    // Mobile validates named filters before listing, in task then project order.
    let task_raw = param(&params, "taskId");
    let project_raw = param(&params, "projectId");
    let task = task_raw.and_then(parse_uuid);
    let project = project_raw.and_then(parse_uuid);
    if task_raw.is_some() || project_raw.is_some() {
        let (has_task, has_project) = sqlx::query_as::<_, (bool, bool)>(
            "SELECT EXISTS(
                 SELECT 1 FROM tasks t
                 JOIN task_projects p ON p.id = t.project_id AND p.user_id = t.user_id
                 WHERE t.user_id = $1 AND t.id = $2 AND t.deleted_at IS NULL
                   AND (t.section_id IS NULL OR EXISTS (
                       SELECT 1 FROM task_sections s WHERE s.id = t.section_id AND s.user_id = $1))
             ), EXISTS(
                 SELECT 1 FROM task_projects p
                 WHERE p.user_id = $1 AND p.id = $3 AND p.deleted_at IS NULL
                   AND (p.parent_project_id IS NULL OR EXISTS (
                       SELECT 1 FROM task_projects parent
                       WHERE parent.id = p.parent_project_id AND parent.user_id = $1))
             )",
        )
        .bind(&user.id)
        .bind(task)
        .bind(project)
        .persistent(*crate::database::PREPARE)
        .fetch_one(&pool)
        .await
        .map_err(ApiError::mobile)?;
        if task_raw.is_some() && !has_task {
            return Ok(not_found("Task not found."));
        }
        if project_raw.is_some() && !has_project {
            return Ok(not_found("Project not found."));
        }
    }

    let filters = Filters {
        task,
        project,
        since,
        until,
        after,
        limit: limit + 1,
    };
    let mut rows = load(&pool, &user.id, filters, true)
        .await
        .map_err(ApiError::mobile)?;
    let next_cursor = (rows.len() > limit).then(|| {
        let last = &rows[limit - 1];
        encode_cursor(LIST, &last.at, &last.id.to_string())
    });
    rows.truncate(limit);
    let items: Vec<_> = rows.into_iter().map(|row| row.present(true)).collect();
    Ok(Json(json!({"items": items, "nextCursor": next_cursor})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_filters_match_javascript_date_precision() {
        let exact = utc_time("2026-02-12T02:03:04.123Z").unwrap();
        assert_eq!(utc_time("2026-02-12T02:03:04.123456Z"), Some(exact));
        assert!(utc_time("2026-02-12T02:03:04Z").is_some());
        for invalid in [
            "2025-02-29T00:00:00Z",
            "0000-01-01T00:00:00Z",
            "2026-01-01T00:00:60Z",
            "2026-01-01T00:00:00+00:00",
        ] {
            assert!(utc_time(invalid).is_none());
        }
    }

    #[test]
    fn malformed_web_filters_cannot_broaden_a_list() {
        for key in ["taskId", "projectId", "since", "until", "limit"] {
            assert!(web_filters(&[(key.into(), "no".into())]).is_none());
        }
    }
}
