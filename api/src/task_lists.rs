//! Mobile task lists. A completed task is its current record, not a historical
//! completion event. The cursor retains the original Postgres microseconds.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    mobile::not_found,
    mobile_tasks::{CHILD_COUNTS, COMMENT_COUNT, Match, TASK_COLUMNS},
    pagination::{decode_cursor, encode_cursor, invalid, param},
    parse_uuid, task_details,
};

const LIST: &str = "completed-tasks";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/tasks/inbox", get(inbox))
        .route("/api/v1/tasks/completed", get(completed))
}

pub(crate) async fn inbox(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let id = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM task_projects WHERE user_id = $1 AND is_inbox AND deleted_at IS NULL LIMIT 1",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let Some(id) = id else {
        // Only Bun can initialize a missing Inbox and bump the sync counter.
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    task_details::project(State(pool), Extension(user), Path(id.to_string())).await
}

#[derive(FromRow)]
struct Completed {
    #[sqlx(flatten)]
    task: Match,
    at: String,
}

pub(crate) async fn completed(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path":"limit", "message":"limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let after = cursor.and_then(|value| decode_cursor(LIST, value));
    if cursor.is_some() && after.is_none() {
        issues
            .push(json!({"path":"cursor", "message":"cursor must be a nextCursor from this list"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };

    let project_raw = param(&params, "projectId");
    let label_raw = param(&params, "labelId");
    let project = project_raw.and_then(parse_uuid);
    let mut label = None;
    if project_raw.is_some() || label_raw.is_some() {
        let (found, name) = sqlx::query_as::<_, (bool, Option<String>)>(
            "SELECT EXISTS(
                SELECT 1 FROM task_projects p
                 WHERE p.user_id = $1 AND p.id = $2 AND p.deleted_at IS NULL
                   AND (p.parent_project_id IS NULL OR EXISTS (
                     SELECT 1 FROM task_projects parent
                      WHERE parent.id = p.parent_project_id AND parent.user_id = $1))
             ), (SELECT name FROM task_labels
                  WHERE user_id = $1 AND id = $3 AND deleted_at IS NULL)",
        )
        .bind(&user.id)
        .bind(project)
        .bind(label_raw.and_then(parse_uuid))
        .persistent(*crate::database::PREPARE)
        .fetch_one(&pool)
        .await
        .map_err(ApiError::mobile)?;
        if project_raw.is_some() && !found {
            return Ok(not_found("Project not found."));
        }
        if label_raw.is_some() && name.is_none() {
            return Ok(not_found("Label not found."));
        }
        label = name;
    }

    // Limit the page before computing comments and child counts.
    let sql = format!(
        "WITH page AS (
            SELECT t.id, p.name AS project_name, p.is_inbox
              FROM tasks t
              JOIN task_projects p ON p.id = t.project_id AND p.user_id = t.user_id
             WHERE t.user_id = $1 AND t.checked AND t.deleted_at IS NULL
               AND (t.section_id IS NULL OR EXISTS (
                   SELECT 1 FROM task_sections s WHERE s.id = t.section_id AND s.user_id = $1))
               AND ($2::uuid IS NULL OR t.project_id = $2)
               AND ($3::text IS NULL OR t.labels @> ARRAY[$3]::text[])
               AND ($4::text IS NULL OR (t.completed_at, t.id) < ($4::text::timestamp, $5::uuid))
             ORDER BY t.completed_at DESC, t.id DESC LIMIT $6
         )
         SELECT {TASK_COLUMNS}, page.project_name, page.is_inbox,
                t.completed_at::text AS at, {COMMENT_COUNT} AS comment_count
           FROM page JOIN tasks t ON t.id = page.id AND t.user_id = $1
           {CHILD_COUNTS}
          ORDER BY t.completed_at DESC, t.id DESC"
    );
    let (at, id) = after.unzip();
    let mut rows = sqlx::query_as::<_, Completed>(&sql)
        .bind(&user.id)
        .bind(project)
        .bind(label)
        .bind(at)
        .bind(id)
        .bind(limit as i64 + 1)
        .persistent(*crate::database::PREPARE)
        .fetch_all(&pool)
        .await
        .map_err(ApiError::mobile)?;
    let next = (rows.len() > limit).then(|| {
        let last = &rows[limit - 1];
        encode_cursor(LIST, &last.at, &last.task.id.to_string())
    });
    rows.truncate(limit);
    let items: Vec<_> = rows.into_iter().map(|row| row.task.mobile_item()).collect();
    Ok(Json(json!({"items":items,"nextCursor":next})).into_response())
}
