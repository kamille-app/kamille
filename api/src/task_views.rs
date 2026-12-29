//! Web task and project reads, plus mobile display preferences. The two
//! private listProjects callers defer to Bun when the account needs an Inbox.
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ApiError, User,
    mobile_tasks::{CHILD_COUNTS, COMMENT_COUNT, Match, TASK_COLUMNS},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/projects", get(projects))
        .route("/api/tasks/{id}", get(task))
        .route("/api/v1/tasks/view-options", get(view_options))
}

pub(crate) async fn task(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let missing = || ApiError::not_found("Task not found");
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    let sql = format!(
        "SELECT {TASK_COLUMNS}, p.name AS project_name, p.is_inbox,
                {COMMENT_COUNT} AS comment_count
           FROM tasks t
           JOIN task_projects p ON p.id = t.project_id AND p.user_id = t.user_id
           {CHILD_COUNTS}
          WHERE t.user_id = $1 AND t.id = $2 AND t.deleted_at IS NULL
            AND (t.section_id IS NULL OR EXISTS (
                 SELECT 1 FROM task_sections s WHERE s.id = t.section_id AND s.user_id = $1))"
    );
    let row = sqlx::query_as::<_, Match>(&sql)
        .bind(&user.id)
        .bind(id)
        .persistent(*crate::database::PREPARE)
        .fetch_optional(&pool)
        .await
        .map_err(|error| ApiError::database(error, "Failed to load task"))?
        .ok_or_else(missing)?;
    let task = row.web_result()["task"].take();
    Ok(Json(json!({ "task": task })))
}

async fn projects(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    Ok(match load_projects(&pool, &user).await? {
        Some(data) => data.into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

pub(crate) async fn load_projects(
    pool: &PgPool,
    user: &User,
) -> Result<Option<Json<Value>>, ApiError> {
    // Use the same snapshot for the Inbox check, project list and open counts.
    let rows = sqlx::query_as::<_, (bool, Value)>(
        r#"SELECT p.is_inbox, json_build_object(
                'id', p.id, 'parentProjectId', parent.id, 'name', p.name,
                'description', p.description, 'color', p.color, 'viewStyle', p.view_style,
                'childOrder', p.child_order, 'defaultOrder', p.default_order,
                'isInbox', p.is_inbox, 'isFavorite', p.is_favorite, 'isCollapsed', p.is_collapsed,
                'isArchived', p.archived_at IS NOT NULL, 'openTaskCount', coalesce(c.open_count, 0),
                'createdAt', to_char(p.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                'updatedAt', to_char(p.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                'version', p.version
           )
           FROM task_projects p
           LEFT JOIN task_projects parent ON parent.id = p.parent_project_id AND parent.user_id = $1
           LEFT JOIN (
                SELECT project_id, count(*) AS open_count
                  FROM tasks WHERE user_id = $1 AND deleted_at IS NULL AND NOT checked
                 GROUP BY project_id
           ) c ON c.project_id = p.id
          WHERE p.user_id = $1 AND p.deleted_at IS NULL
          ORDER BY p.is_inbox DESC, p.child_order, p.created_at, p.id"#,
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
    .map_err(|error| ApiError::database(error, "Failed to list projects"))?;
    if !matches!(rows.first(), Some((true, _))) {
        return Ok(None);
    }
    let projects: Vec<_> = rows.into_iter().map(|(_, project)| project).collect();
    Ok(Some(Json(json!({ "projects": projects }))))
}

pub(crate) async fn view_options(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // Start with the unique live Inbox. Zero rows means Bun needs to create it.
    // A left join keeps the Inbox row even when no settings have been saved.
    // Match complete strings, including any colons inside a label's name.
    let rows = sqlx::query_as::<_, (Option<String>, Option<Value>)>(
        "SELECT o.view_key,
                CASE WHEN o.view_key IN ('today', 'upcoming', 'inbox')
                       OR coalesce(l.id, p.id, f.id) IS NOT NULL
                     THEN json_build_object(
                         'view', split_part(o.view_key, ':', 1), 'viewId', coalesce(l.id, p.id, f.id),
                         'groupBy', o.grouped_by, 'sortBy', o.sorted_by, 'sortOrder', o.sort_order,
                         'showCompleted', o.show_completed,
                         'priority', 5 - o.priority_filter, 'label', o.label_filter
                     )
                END
           FROM task_projects inbox
           LEFT JOIN task_view_options o ON o.user_id = inbox.user_id
           LEFT JOIN task_labels l ON l.user_id = $1 AND l.deleted_at IS NULL
                 AND o.view_key = 'label:' || l.name
           LEFT JOIN task_projects p ON p.user_id = $1 AND p.deleted_at IS NULL
                 AND o.view_key = 'project:' || p.id::text
           LEFT JOIN task_filters f ON f.user_id = $1 AND f.deleted_at IS NULL
                 AND o.view_key = 'filter:' || f.id::text
          WHERE inbox.user_id = $1 AND inbox.is_inbox AND inbox.deleted_at IS NULL",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let Some(items) = visible_options(rows) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(Json(json!({ "items": items, "nextCursor": null })).into_response())
}

fn visible_options(rows: Vec<(Option<String>, Option<Value>)>) -> Option<Vec<Value>> {
    if rows.is_empty() {
        return None;
    }
    let mut views: Vec<_> = rows
        .into_iter()
        .filter_map(|(key, row)| key.zip(row))
        .collect();
    // JavaScript sorts strings by UTF-16 code unit, independent of DB collation.
    views.sort_unstable_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
    Some(views.into_iter().map(|(_, item)| item).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_inbox_is_distinct_from_empty_or_stale_preferences() {
        assert_eq!(visible_options(vec![]), None);
        assert_eq!(visible_options(vec![(None, None)]), Some(vec![]));
        let stale = (Some("project:removed".to_owned()), None);
        assert_eq!(visible_options(vec![stale]), Some(vec![]));
    }

    #[test]
    fn label_keys_sort_like_javascript() {
        let rows = vec![
            (Some("label:\u{e000}".to_owned()), Some(json!(1))),
            (Some("label:🍉".to_owned()), Some(json!(2))),
        ];
        assert_eq!(visible_options(rows), Some(vec![json!(2), json!(1)]));
    }
}
