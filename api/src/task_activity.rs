//! Task activity for the private adapter and the standalone API.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{NaiveDateTime, Timelike};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    mobile::not_found,
    pagination::{invalid, is_timestamp, param},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/{id}/comments", get(comments))
        .route("/api/v1/tasks/{id}/comments", get(comments))
        .route("/api/tasks/history", get(history))
        .route("/api/v1/tasks/history", get(history))
}

pub(crate) async fn comments(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    uri: Uri,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    let missing = || {
        if mobile {
            not_found("Task not found.")
        } else {
            ApiError::not_found("Task not found").into_response()
        }
    };
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing());
    };
    let state = sqlx::query_as::<_, (bool, bool)>(
        "SELECT EXISTS (SELECT 1 FROM public.kamille_api_todoist WHERE user_id = $1),
                EXISTS (SELECT 1 FROM todoist_links
                         WHERE user_id = $1 AND kind = 'task' AND local_id = $2 AND remote_id <> '')
           FROM tasks WHERE user_id = $1 AND id = $2 AND deleted_at IS NULL",
    )
    .bind(&user.id)
    .bind(id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to load comments")
        }
    })?;
    let status = match state {
        None => return Ok(missing()),
        Some((true, true)) => return Ok(StatusCode::NO_CONTENT.into_response()),
        Some((true, false)) => "not_synced",
        Some((false, _)) => "not_connected",
    };
    Ok(Json(if mobile {
        json!({"availability": format!("todoist_{status}"), "isStale": false, "items": [], "nextCursor": null})
    } else {
        json!({"todoist": status, "comments": [], "notice": null})
    }).into_response())
}

const PAGE_SIZE: usize = 50;
const LOCAL: [&str; 6] = [
    "task:added",
    "task:completed",
    "task:uncompleted",
    "task:deleted",
    "project:added",
    "project:archived",
];
pub(crate) const EVENTS: [&str; 14] = [
    "task:added",
    "task:updated",
    "task:completed",
    "task:uncompleted",
    "task:deleted",
    "task:moved",
    "comment:added",
    "comment:deleted",
    "project:added",
    "project:renamed",
    "project:archived",
    "project:unarchived",
    "project:joined",
    "project:left",
];

fn utc_time(raw: &str) -> Option<NaiveDateTime> {
    if !raw.contains('T') || !raw.ends_with('Z') || !is_timestamp(raw) {
        return None;
    }
    let at = NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.fZ").ok()?;
    at.with_nanosecond(at.nanosecond() / 1_000_000 * 1_000_000)
}

pub(crate) fn mobile_cursor(cursor: &str) -> String {
    URL_SAFE_NO_PAD.encode(json!(["task-history", cursor]).to_string())
}

fn unwrap_cursor(raw: &str) -> Option<String> {
    let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [list, cursor]: [String; 2] = serde_json::from_slice(&bytes).ok()?;
    (list == "task-history" && mobile_cursor(&cursor) == raw).then_some(cursor)
}

fn local_cursor(raw: &str) -> Option<(NaiveDateTime, String)> {
    let bytes = URL_SAFE_NO_PAD.decode(raw.strip_prefix("k:")?).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let at = utc_time(value["at"].as_str()?)?;
    let id = value["id"].as_str()?;
    let (prefix, key) = id.split_once(':')?;
    if !matches!(
        prefix.to_ascii_lowercase().as_str(),
        "a" | "c" | "u" | "d" | "pa" | "pr"
    ) || key.len() != 36
        || !key.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        return None;
    }
    Some((at, id.to_owned()))
}

#[derive(FromRow)]
struct Event {
    id: String,
    event: String,
    at: String,
    task_id: Option<Uuid>,
    content: String,
    project_id: Uuid,
    name: String,
    color: String,
    via: Option<String>,
}

impl Event {
    fn cursor(&self, mobile: bool) -> String {
        let body = json!({"at": self.at, "id": self.id});
        let raw = format!("k:{}", URL_SAFE_NO_PAD.encode(body.to_string()));
        if mobile { mobile_cursor(&raw) } else { raw }
    }

    fn present(self, mobile: bool) -> Value {
        let project = (!self.name.is_empty()).then(|| {
            json!({
                "id": self.project_id, "name": self.name, "color": self.color
            })
        });
        let mut item = json!({
            "id": format!("k:{}", self.id), "event": self.event, "at": self.at,
            "taskId": self.task_id, "project": project, "change": null,
        });
        if mobile {
            item["text"] = json!(self.content);
            item["taskTitle"] = Value::Null;
            item["via"] = json!(self.via.map(|via| via.to_ascii_lowercase()));
        } else {
            item["content"] = json!(self.content);
            item["parentContent"] = Value::Null;
            item["via"] = json!(self.via);
        }
        item
    }
}

// Creation times within five seconds of linking represent imports. Keep
// completion snapshots even after a task disappears, but drop its live ID.
const HISTORY: &str = r#"
WITH events AS (
    SELECT e.id, e.event, e.at, t.project_id, c.content,
           CASE WHEN t.deleted_at IS NULL THEN t.id END AS task_id, e.via
      FROM task_completions c
      JOIN tasks t ON t.id = c.task_id AND t.user_id = c.user_id
      CROSS JOIN LATERAL (VALUES
         ('c:' || c.id, 'task:completed', c.completed_at, CASE WHEN c.source = 'todoist' THEN 'Todoist' END),
         ('u:' || c.id, 'task:uncompleted', c.undone_at, NULL)
      ) AS e(id, event, at, via)
     WHERE c.user_id = $1 AND ($2::uuid IS NULL OR t.project_id = $2)
    UNION ALL
    SELECT e.id, e.event, e.at, t.project_id, t.content,
           CASE WHEN t.deleted_at IS NULL THEN t.id END, NULL
      FROM tasks t
      CROSS JOIN LATERAL (VALUES
         ('a:' || t.id, 'task:added', t.created_at),
         ('d:' || t.id, 'task:deleted', t.deleted_at)
      ) AS e(id, event, at)
     WHERE t.user_id = $1 AND ($2 IS NULL OR t.project_id = $2)
       AND (e.event <> 'task:added' OR NOT EXISTS (
           SELECT 1 FROM todoist_links l WHERE l.user_id = t.user_id AND l.kind = 'task'
             AND l.local_id = t.id AND l.created_at <= t.created_at + interval '5 seconds'))
    UNION ALL
    SELECT e.id, e.event, e.at, p.id, p.name, NULL, NULL
      FROM task_projects p
      CROSS JOIN LATERAL (VALUES
         ('pa:' || p.id, 'project:added', p.created_at),
         ('pr:' || p.id, 'project:archived', p.archived_at)
      ) AS e(id, event, at)
     WHERE p.user_id = $1 AND NOT p.is_inbox AND ($2 IS NULL OR p.id = $2)
       AND (e.event <> 'project:added' OR NOT EXISTS (
           SELECT 1 FROM todoist_links l WHERE l.user_id = p.user_id AND l.kind = 'project'
             AND l.local_id = p.id AND l.created_at <= p.created_at + interval '5 seconds'))
), history AS (
    SELECT id, event, date_trunc('milliseconds', at) AS at, project_id, content, task_id, via
      FROM events WHERE at IS NOT NULL AND event = ANY($3::text[])
)
SELECT h.id, h.event, to_char(h.at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS at,
       h.project_id, h.content, h.task_id, h.via, p.name, coalesce(p.color, 'charcoal') AS color
  FROM history h JOIN task_projects p ON p.id = h.project_id AND p.user_id = $1
 WHERE ($4::timestamp IS NULL OR h.at >= $4)
   AND ($5::timestamp IS NULL OR h.at < $5)
   AND ($6::timestamp IS NULL OR (h.at, h.id) < ($6, $7::text))
 ORDER BY h.at DESC, h.id DESC LIMIT $8"#;

pub(crate) async fn history(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
    uri: Uri,
) -> Result<Response, ApiError> {
    read_history(&pool, &user, &params, &uri, None).await
}

pub(crate) async fn read_history(
    pool: &PgPool,
    user: &User,
    params: &[(String, String)],
    uri: &Uri,
    writer: Option<&PgPool>,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    let value = |name: &str| param(params, name).filter(|raw| mobile || !raw.is_empty());
    let mut issues = Vec::new();
    let cursor = value("cursor");
    let inner = if mobile {
        cursor.and_then(unwrap_cursor)
    } else {
        cursor.map(str::to_owned)
    };
    let local = inner.as_deref().and_then(local_cursor);
    let remote = inner
        .as_deref()
        .and_then(|s| s.strip_prefix("t:"))
        .is_some_and(|s| {
            s.starts_with(|c: char| !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
        });
    if mobile && cursor.is_some() && !remote && local.is_none() {
        issues.push(
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list"}),
        );
    }
    let mut time = |name: &str| {
        let raw = value(name)?;
        let at = utc_time(raw);
        if at.is_none() {
            issues.push(json!({"path": name, "message": format!("{name} must be a UTC time such as 2026-12-01T00:00:00.000Z")}));
        }
        at
    };
    let since = time("since");
    let until = time("until");
    let events: Vec<&str> =
        value("events").map_or_else(|| LOCAL.to_vec(), |raw| raw.split(',').collect());
    if events.iter().any(|e| !EVENTS.contains(e)) {
        issues.push(json!({"path": "events", "message": format!("events must be any of {}", EVENTS.join(","))}));
    }
    // The website accepts Date.parse and legacy cursor forms. Defer any
    // unrecognized form so a failed parse never broadens a history request.
    if !issues.is_empty() {
        return Ok(if mobile {
            invalid(issues)
        } else {
            StatusCode::NO_CONTENT.into_response()
        });
    }
    let local_page = inner.as_deref().is_some_and(|raw| raw.starts_with("k:"));
    if writer.is_none() && local_page && local.is_none() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let project = value("projectId").and_then(parse_uuid);
    if value("projectId").is_some() && project.is_none() {
        return Ok(if mobile {
            not_found("Project not found.")
        } else {
            StatusCode::NO_CONTENT.into_response()
        });
    }

    let error = |e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to list task history")
        }
    };
    let (exists, linked) = sqlx::query_as::<_, (bool, bool)>(
        "SELECT EXISTS (
            SELECT 1 FROM task_projects p WHERE p.user_id = $1 AND p.id = $2 AND p.deleted_at IS NULL
              AND (p.parent_project_id IS NULL OR EXISTS (
                   SELECT 1 FROM task_projects parent WHERE parent.id = p.parent_project_id AND parent.user_id = $1))
         ), EXISTS (SELECT 1 FROM public.kamille_api_todoist WHERE user_id = $1)
            AND ($2::uuid IS NULL OR EXISTS (
                SELECT 1 FROM todoist_links WHERE user_id = $1 AND kind = 'project' AND local_id = $2))",
    )
    .bind(&user.id)
    .bind(project)
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await
    .map_err(error)?;
    if mobile && project.is_some() && !exists {
        return Ok(not_found("Project not found."));
    }
    let reconnect = linked && !local_page;
    if reconnect {
        #[cfg(feature = "native-auth")]
        if let Some(writer) = writer {
            let request = crate::public::task_history::Request {
                reader: pool,
                writer,
                owner: &user.id,
                app: mobile,
                project,
                since,
                until,
                events: value("events"),
                cursor: inner.as_deref(),
            };
            if let Some(reply) = request.read().await {
                return Ok(reply);
            }
        } else {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        #[cfg(not(feature = "native-auth"))]
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    let (at, id) = local.unzip();
    let mut rows = if events.iter().any(|e| LOCAL.contains(e)) {
        sqlx::query_as::<_, Event>(HISTORY)
            .bind(&user.id)
            .bind(project)
            .bind(events)
            .bind(since)
            .bind(until)
            .bind(at)
            .bind(id)
            .bind((PAGE_SIZE + 1) as i64)
            .persistent(*crate::database::PREPARE)
            .fetch_all(pool)
            .await
            .map_err(error)?
    } else {
        Vec::new()
    };
    let next = (rows.len() > PAGE_SIZE).then(|| rows[PAGE_SIZE - 1].cursor(mobile));
    rows.truncate(PAGE_SIZE);
    let entries: Vec<_> = rows
        .into_iter()
        .map(|entry| entry.present(mobile))
        .collect();
    Ok(Json(if mobile {
        json!({"source":"kamille", "needsReconnect":reconnect, "historyDays":null,
               "events":LOCAL, "items":entries, "nextCursor":next})
    } else {
        json!({"source":"kamille", "notice":reconnect.then_some("Reconnect Todoist to see all your activity there. Showing what Kamille recorded."), "historyDays":null,
               "supports":LOCAL, "entries":entries, "nextCursor":next})
    })
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_cursors_are_scoped_and_round_trip_both_layers() {
        let event = Event {
            id: format!("pr:{}", Uuid::nil()),
            event: "project:archived".into(),
            at: "2026-02-01T01:02:03.123Z".into(),
            task_id: None,
            content: "Work".into(),
            project_id: Uuid::nil(),
            name: "Work".into(),
            color: "blue".into(),
            via: None,
        };
        let raw = event.cursor(false);
        assert_eq!(unwrap_cursor(&event.cursor(true)), Some(raw.clone()));
        assert_eq!(
            local_cursor(&raw),
            Some((utc_time(&event.at).unwrap(), event.id))
        );
        assert!(unwrap_cursor(&format!("{}=", mobile_cursor(&raw))).is_none());
        assert!(
            unwrap_cursor(&URL_SAFE_NO_PAD.encode(json!(["other", raw]).to_string())).is_none()
        );
        assert!(local_cursor("k:bad").is_none());
    }

    #[test]
    fn date_bounds_truncate_like_javascript() {
        assert_eq!(
            utc_time("2026-02-01T01:02:03.123999Z"),
            utc_time("2026-02-01T01:02:03.123Z")
        );
        assert!(utc_time("2026-02-01T01:02:03Z").is_some());
        assert!(utc_time("2026-02-29T01:02:03Z").is_none());
        assert!(utc_time("2026-02-01T01:02:03+00:00").is_none());
    }
}
