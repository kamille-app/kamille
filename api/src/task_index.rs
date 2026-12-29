//! Shared task reads. The caller owns validation responses and first-use Inbox creation.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    ApiError, User,
    database::PREPARE,
    due_tasks::{IN_DAY_ORDER, OPEN_AND_DATED, mobile_day},
    mobile_tasks::{CHILD_COUNTS, COMMENT_COUNT, Match, TASK_COLUMNS},
    nutrition::js_trim,
    pagination::param,
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks", get(list))
        .route("/api/v1/tasks/overview", get(overview::<false>))
}

#[derive(Debug, PartialEq)]
pub(crate) enum View {
    Inbox,
    Project(Uuid),
    Label(String),
    Subtasks(Uuid),
    Today(NaiveDate),
    Upcoming,
}

pub(crate) fn web_query(
    params: &[(String, String)],
) -> Result<(View, bool), (&'static str, &'static str)> {
    // textParam drops NUL bytes. Each nonempty argument must be valid,
    // even if that view will not use it.
    let text = |name| param(params, name).unwrap_or("").replace('\0', "");
    let id = |name| match text(name).as_str() {
        "" => Ok(None),
        raw => parse_uuid(raw).map(Some).ok_or((name, "must be a UUID")),
    };
    let project = id("projectId")?;
    let parent = id("parentTaskId")?;
    let completed = match text("completed").as_str() {
        "" | "false" => false,
        "true" => true,
        _ => return Err(("completed", "must be true or false")),
    };
    let today = match text("today").as_str() {
        "" => None,
        raw => {
            let invalid = ("today", "must be a YYYY-MM-DD date");
            let day = raw.parse::<NaiveDate>().map_err(|_| invalid)?;
            // Date.UTC interprets years 00 through 99 as 1900 through 1999.
            if raw.len() != 10 || raw < "0100-01-01" || day.to_string() != raw {
                return Err(invalid);
            }
            Some(day)
        }
    };
    let label = text("label");
    let trimmed = js_trim(&label);
    if !label.is_empty() && !(1..=60).contains(&trimmed.encode_utf16().count()) {
        return Err(("label", "must contain 1 to 60 characters"));
    }
    if trimmed
        .contains(|c: char| c == '@' || (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
    {
        return Err(("label", "must not contain spaces or @"));
    }
    let day = today.ok_or(("today", "today is required for this view"));
    let view = match text("view").as_str() {
        "inbox" => View::Inbox,
        "project" => {
            View::Project(project.ok_or(("projectId", "projectId is required for this view"))?)
        }
        "label" if trimmed.is_empty() => return Err(("label", "label is required for this view")),
        "label" => View::Label(trimmed.to_owned()),
        "subtasks" => View::Subtasks(
            parent.ok_or(("parentTaskId", "parentTaskId is required for this view"))?,
        ),
        "today" => View::Today(day?),
        "upcoming" => {
            day?;
            View::Upcoming
        }
        _ => return Err(("view", "must be a supported task view")),
    };
    Ok((view, completed))
}

fn list_error(error: sqlx::Error) -> ApiError {
    ApiError::database(error, "Failed to list tasks")
}

const LIVE: &str = "t.user_id = $1 AND p.user_id = $1 AND t.deleted_at IS NULL
    AND (t.section_id IS NULL OR EXISTS (
        SELECT 1 FROM task_sections s WHERE s.id = t.section_id AND s.user_id = $1))";

async fn list(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let Ok((view, completed)) = web_query(&params) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(match load_list(&pool, &user, view, completed).await? {
        Some(data) => data.into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

// None means the user does not have an Inbox yet.
pub(crate) async fn load_list(
    pool: &PgPool,
    user: &User,
    view: View,
    completed: bool,
) -> Result<Option<Json<Value>>, ApiError> {
    let select = format!(
        "SELECT {TASK_COLUMNS}, p.name AS project_name, p.is_inbox,
                {COMMENT_COUNT} AS comment_count
           FROM tasks t JOIN task_projects p ON p.id = t.project_id
           {CHILD_COUNTS}"
    );
    let rows = match view {
        View::Today(_) | View::Upcoming => {
            let through = if let View::Today(day) = view {
                Some(day)
            } else {
                None
            };
            let sql = format!(
                "{select} WHERE {OPEN_AND_DATED} AND ($2::date IS NULL OR t.due_date <= $2)
                 ORDER BY t.due_date, {IN_DAY_ORDER} LIMIT 500"
            );
            sqlx::query_as::<_, Match>(&sql)
                .bind(&user.id)
                .bind(through)
                .persistent(*PREPARE)
                .fetch_all(pool)
                .await
                .map_err(list_error)?
        }
        View::Subtasks(parent) => {
            let check = format!(
                "SELECT EXISTS(SELECT FROM tasks t JOIN task_projects p ON p.id = t.project_id
                 WHERE {LIVE} AND t.id = $2)"
            );
            if !sqlx::query_scalar::<_, bool>(&check)
                .bind(&user.id)
                .bind(parent)
                .persistent(*PREPARE)
                .fetch_one(pool)
                .await
                .map_err(list_error)?
            {
                return Err(ApiError::not_found("Task not found"));
            }
            let sql = format!(
                "{select} WHERE {LIVE} AND t.parent_task_id = $2
                 ORDER BY t.checked, t.child_order, t.created_at, t.id"
            );
            sqlx::query_as::<_, Match>(&sql)
                .bind(&user.id)
                .bind(parent)
                .persistent(*PREPARE)
                .fetch_all(pool)
                .await
                .map_err(list_error)?
        }
        scope => {
            let order = if completed {
                "t.completed_at DESC LIMIT 100"
            } else {
                "t.child_order, t.created_at, t.id"
            };
            let (project, label) = match scope {
                View::Inbox => {
                    let inbox = sqlx::query_scalar::<_, Uuid>(
                        "SELECT id FROM task_projects WHERE user_id = $1 AND is_inbox AND deleted_at IS NULL LIMIT 1"
                    ).bind(&user.id).persistent(*PREPARE).fetch_optional(pool).await.map_err(list_error)?;
                    let Some(id) = inbox else {
                        return Ok(None);
                    };
                    (Some(id), None)
                }
                View::Project(id) => {
                    let found = sqlx::query_scalar::<_, bool>(
                        "SELECT EXISTS(SELECT FROM task_projects p WHERE p.user_id = $1
                            AND p.id = $2 AND p.deleted_at IS NULL
                            AND (p.parent_project_id IS NULL OR EXISTS (
                                SELECT 1 FROM task_projects parent
                                WHERE parent.id = p.parent_project_id AND parent.user_id = $1)))",
                    )
                    .bind(&user.id)
                    .bind(id)
                    .persistent(*PREPARE)
                    .fetch_one(pool)
                    .await
                    .map_err(list_error)?;
                    if !found {
                        return Err(ApiError::not_found("Project not found"));
                    }
                    (Some(id), None)
                }
                View::Label(name) => (None, Some(name)),
                _ => unreachable!(),
            };
            let sql = format!(
                "{select} WHERE {LIVE} AND t.checked = $2 AND
                 (t.project_id = $3 OR ($4::text IS NOT NULL AND t.labels @> ARRAY[$4]::text[]))
                 ORDER BY {order}"
            );
            sqlx::query_as::<_, Match>(&sql)
                .bind(&user.id)
                .bind(completed)
                .bind(project)
                .bind(label)
                .persistent(*PREPARE)
                .fetch_all(pool)
                .await
                .map_err(list_error)?
        }
    };
    let tasks: Vec<_> = rows
        .into_iter()
        .map(|row| row.web_result()["task"].take())
        .collect();
    Ok(Some(Json(json!({ "tasks": tasks }))))
}

pub(crate) async fn overview<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let (day, zone) = match mobile_day::<DIRECT>(&pool, &user.id, param(&params, "timeZone")).await
    {
        Ok(day) => day,
        Err(response) => return Ok(response),
    };
    // Keep all counts and lists in one snapshot. Project badges count open
    // tasks even in archived projects, but the due badges exclude archives.
    let sql = format!(
        r#"WITH projects AS (
                SELECT p.id, p.name, p.description, p.color, p.view_style, p.child_order,
                       p.is_inbox, p.is_favorite, p.is_collapsed, p.archived_at, p.version,
                       p.created_at, p.updated_at, parent.id AS parent_id
                  FROM task_projects p
                  LEFT JOIN task_projects parent ON parent.id = p.parent_project_id AND parent.user_id = $1
                 WHERE p.user_id = $1 AND p.deleted_at IS NULL
            ), open_counts AS (
                SELECT t.project_id, count(*) AS n FROM tasks t
                  JOIN projects p ON p.id = t.project_id
                 WHERE t.user_id = $1 AND t.deleted_at IS NULL AND NOT t.checked
                 GROUP BY t.project_id
            )
            SELECT json_build_object(
              'projects', (SELECT json_agg(json_build_object(
                    'id', p.id, 'parentId', p.parent_id, 'name', p.name, 'description', p.description,
                    'color', p.color, 'viewStyle', p.view_style, 'order', p.child_order,
                    'isInbox', p.is_inbox, 'isFavorite', p.is_favorite, 'isCollapsed', p.is_collapsed,
                    'isArchived', p.archived_at IS NOT NULL, 'version', p.version,
                    'createdAt', to_char(p.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                    'updatedAt', to_char(p.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
                ) ORDER BY p.is_inbox DESC, p.child_order, p.created_at, p.id) FROM projects p),
              'sections', coalesce((SELECT json_agg(json_build_object(
                    'id', s.id, 'projectId', s.project_id, 'name', s.name, 'description', s.description,
                    'order', s.section_order, 'isArchived', s.archived_at IS NOT NULL, 'version', s.version,
                    'createdAt', to_char(s.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                    'updatedAt', to_char(s.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
                ) ORDER BY s.section_order, s.created_at, s.id)
                 FROM task_sections s
                 JOIN task_projects p ON p.id = s.project_id AND p.user_id = s.user_id
                WHERE s.user_id = $1 AND s.deleted_at IS NULL), '[]'::json),
              'labels', coalesce((SELECT json_agg(json_build_object(
                    'id', id, 'name', name, 'color', color, 'order', item_order, 'isFavorite', is_favorite, 'version', version
                ) ORDER BY item_order, name) FROM task_labels WHERE user_id = $1 AND deleted_at IS NULL), '[]'::json),
              'filters', coalesce((SELECT json_agg(json_build_object(
                    'id', id, 'name', name, 'query', query, 'color', color, 'order', item_order,
                    'isFavorite', is_favorite, 'version', version
                ) ORDER BY item_order, name, created_at) FROM task_filters WHERE user_id = $1 AND deleted_at IS NULL), '[]'::json),
              'counts', (SELECT json_build_object(
                    'overdue', count(*) FILTER (WHERE t.due_date < $2),
                    'today', count(*) FILTER (WHERE t.due_date = $2),
                    'openByProject', coalesce((SELECT json_object_agg(project_id, n) FROM open_counts), '{{}}'::json)
                ) FROM tasks t JOIN task_projects p ON p.id = t.project_id WHERE {OPEN_AND_DATED})
            ) WHERE EXISTS (SELECT FROM projects WHERE is_inbox)"#
    );
    let Some(mut result) = sqlx::query_scalar::<_, Value>(&sql)
        .bind(&user.id)
        .bind(day)
        .persistent(*PREPARE)
        .fetch_optional(&pool)
        .await
        .map_err(ApiError::mobile)?
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    result["today"] = json!(day);
    result["timeZone"] = json!(zone);
    Ok(Json(result).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(fields: &[(&str, &str)]) -> Option<(View, bool)> {
        let params = fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<Vec<_>>();
        web_query(&params).ok()
    }

    #[test]
    fn web_list_keeps_first_query_value_and_cleans_text() {
        assert_eq!(
            parse(&[
                ("view", "label"),
                ("view", "inbox"),
                ("label", "\u{feff}a\0bc  "),
                ("completed", "true")
            ]),
            Some((View::Label("abc".into()), true))
        );
        assert_eq!(
            parse(&[("view", "inbox"), ("completed", "")]),
            Some((View::Inbox, false))
        );
    }

    #[test]
    fn web_list_defers_invalid_and_incomplete_queries() {
        for (view, key, value) in [
            ("inbox", "completed", "yes"),
            ("today", "today", "2026-02-29"),
            ("upcoming", "today", ""),
            ("project", "projectId", "unknown"),
            ("label", "label", "two words"),
            ("label", "label", "@home"),
            ("subtasks", "parentTaskId", ""),
            ("inbox", "parentTaskId", "invalid"),
        ] {
            assert_eq!(parse(&[("view", view), (key, value)]), None);
        }
    }
}
