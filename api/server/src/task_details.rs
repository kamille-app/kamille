//! Token-client detail pages.
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    ApiError, User,
    mobile::not_found,
    mobile_tasks::{CHILD_COUNTS, COMMENT_COUNT, Match, TASK_COLUMNS},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/tasks/{id}", get(task))
        .route("/api/v1/tasks/labels/{id}", get(label))
        .route("/api/v1/tasks/projects/{id}", get(project))
}

enum Scope {
    Task,
    Label,
    Project,
}

// These views expose the entire list. Only task details include completed
// children. Only the project page hides tasks in its live archived sections.
async fn rows(pool: &PgPool, user: &str, scope: Scope, id: Uuid) -> Result<Vec<Match>, ApiError> {
    let selection = match scope {
        Scope::Task => "(t.id = $2 OR t.parent_task_id = $2)
            ORDER BY (t.id = $2) DESC, t.checked, t.child_order, t.created_at, t.id",
        Scope::Label => "NOT t.checked AND EXISTS (
                SELECT 1 FROM task_labels l
                 WHERE l.id = $2 AND l.user_id = $1 AND l.deleted_at IS NULL
                   AND t.labels @> ARRAY[l.name]::text[]
            ) ORDER BY t.child_order, t.created_at, t.id",
        Scope::Project => "t.project_id = $2 AND NOT t.checked
            AND (s.project_id IS DISTINCT FROM $2 OR s.archived_at IS NULL OR s.deleted_at IS NOT NULL)
            ORDER BY t.child_order, t.created_at, t.id",
    };
    // User input is bound. All SQL fragments are local constants.
    let sql = format!(
        "SELECT {TASK_COLUMNS}, p.name AS project_name, p.is_inbox,
                {COMMENT_COUNT} AS comment_count
           FROM tasks t
           JOIN task_projects p ON p.id = t.project_id AND p.user_id = t.user_id
           LEFT JOIN task_sections s ON s.id = t.section_id AND s.user_id = t.user_id
           {CHILD_COUNTS}
          WHERE t.user_id = $1 AND t.deleted_at IS NULL
            AND (t.section_id IS NULL OR s.id IS NOT NULL)
            AND {selection}"
    );
    sqlx::query_as::<_, Match>(&sql)
        .bind(user)
        .bind(id)
        .persistent(*crate::database::PREPARE)
        .fetch_all(pool)
        .await
        .map_err(ApiError::mobile)
}

async fn task(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let missing = || not_found("Task not found.");
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing());
    };
    let mut items = rows(&pool, &user.id, Scope::Task, id).await?.into_iter();
    let Some(parent) = items.next().filter(|row| row.id == id) else {
        return Ok(missing());
    };
    let subtasks: Vec<_> = items.map(Match::mobile_item).collect();
    Ok(Json(json!({"task": parent.mobile_item(), "subtasks": subtasks})).into_response())
}

async fn label(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let missing = || not_found("Label not found.");
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing());
    };
    let label = sqlx::query_scalar::<_, Value>(
        "SELECT json_build_object(
             'id', id, 'name', name, 'color', color, 'order', item_order,
             'isFavorite', is_favorite, 'version', version
         ) FROM task_labels
          WHERE user_id = $1 AND id = $2 AND deleted_at IS NULL",
    )
    .bind(&user.id)
    .bind(id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let Some(label) = label else {
        return Ok(missing());
    };
    let tasks: Vec<_> = rows(&pool, &user.id, Scope::Label, id)
        .await?
        .into_iter()
        .map(Match::mobile_item)
        .collect();
    Ok(Json(json!({"label": label, "tasks": tasks})).into_response())
}

pub(crate) async fn project(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let missing = || not_found("Project not found.");
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing());
    };
    let found = sqlx::query_as::<_, (Value, Value)>(
        r#"SELECT json_build_object(
                'id', p.id, 'parentId', p.parent_project_id,
                'name', p.name, 'description', p.description, 'color', p.color,
                'viewStyle', p.view_style, 'order', p.child_order,
                'isInbox', p.is_inbox, 'isFavorite', p.is_favorite, 'isCollapsed', p.is_collapsed,
                'isArchived', p.archived_at IS NOT NULL, 'version', p.version,
                'createdAt', to_char(p.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                'updatedAt', to_char(p.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
            ), coalesce((
                SELECT json_agg(json_build_object(
                    'id', s.id, 'projectId', s.project_id,
                    'name', s.name, 'description', s.description, 'order', s.section_order,
                    'isArchived', false, 'version', s.version,
                    'createdAt', to_char(s.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                    'updatedAt', to_char(s.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
                ) ORDER BY s.section_order, s.created_at, s.id)
                  FROM task_sections s
                 WHERE s.project_id = p.id AND s.user_id = $1
                   AND s.deleted_at IS NULL AND s.archived_at IS NULL
            ), '[]'::json)
           FROM task_projects p
          WHERE p.user_id = $1 AND p.id = $2 AND p.deleted_at IS NULL
            AND (p.parent_project_id IS NULL OR EXISTS (
                SELECT 1 FROM task_projects parent
                 WHERE parent.id = p.parent_project_id AND parent.user_id = $1))"#,
    )
    .bind(&user.id)
    .bind(id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let Some((project, sections)) = found else {
        return Ok(missing());
    };
    let tasks: Vec<_> = rows(&pool, &user.id, Scope::Project, id)
        .await?
        .into_iter()
        .map(Match::mobile_item)
        .collect();
    Ok(Json(json!({"project": project, "sections": sections, "tasks": tasks})).into_response())
}
