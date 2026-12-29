//! Reorder local siblings. Only the changes are returned, including moved
//! siblings the request omitted. SQL collects counts in the same transaction.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/reorder", post(write))
        .layer(DefaultBodyLimit::max(40_960))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    task_ids: Vec<String>,
}

fn command(body: &[u8]) -> Option<Vec<Uuid>> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Input { task_ids } = serde_json::from_slice(body).ok()?;
    if !(1..=1000).contains(&task_ids.len()) {
        return None;
    }
    // Bun already deduplicated the list, preserving first occurrences.
    let mut seen = HashSet::new();
    task_ids
        .iter()
        .map(|raw| {
            let id = parse_uuid(raw)?;
            (!raw.bytes().any(|b| b.is_ascii_uppercase()) && seen.insert(id)).then_some(id)
        })
        .collect()
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Due {
    pub(crate) date: String,
    pub(crate) time: Option<String>,
    pub(crate) timezone: Option<String>,
    pub(crate) string: String,
    pub(crate) is_recurring: bool,
    pub(crate) lang: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Deadline {
    date: String,
    lang: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Duration {
    amount: i32,
    unit: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Counts {
    pub(crate) total: u32,
    pub(crate) done: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Task {
    pub(crate) id: Uuid,
    pub(crate) project_id: Uuid,
    pub(crate) section_id: Option<Uuid>,
    pub(crate) parent_task_id: Option<Uuid>,
    content: String,
    description: String,
    priority: u8,
    labels: Vec<String>,
    pub(crate) due: Option<Due>,
    deadline: Option<Deadline>,
    duration: Option<Duration>,
    pub(crate) child_order: i32,
    pub(crate) day_order: i32,
    is_collapsed: bool,
    is_uncompletable: bool,
    pub(crate) checked: bool,
    completed_at: Option<String>,
    created_at: String,
    updated_at: String,
    pub(crate) version: i32,
    pub(crate) subtasks: Counts,
    comment_count: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    tasks: Vec<Task>,
}

// Shared by the local-only task writers. Linked Todoist rows are handed
// off before mutation, so a nonzero comment count would be unexpected.
pub(crate) fn valid(t: &Task) -> bool {
    t.comment_count == 0 && valid_snapshot(t)
}

pub(crate) fn valid_snapshot(t: &Task) -> bool {
    (1..=4).contains(&t.priority)
        && t.version >= 1
        && t.subtasks.done <= t.subtasks.total
        && t.completed_at.is_some() == t.checked
        && t.duration
            .as_ref()
            .is_none_or(|d| d.amount > 0 && matches!(d.unit.as_str(), "minute" | "day"))
}

fn valid_reply(ids: &[Uuid], reply: &Reply) -> bool {
    let mut seen = HashSet::new();
    let mut previous = 0;
    for t in &reply.tasks {
        if !(1..=1000).contains(&t.child_order)
            || t.child_order <= previous
            || !seen.insert(t.id)
            || t.version < 2
            || !valid(t)
        {
            return false;
        }
        // Unchanged positions do not appear in the reply.
        match ids.get((t.child_order - 1) as usize) {
            Some(requested) if *requested != t.id => return false,
            None if ids.contains(&t.id) => return false,
            _ => {}
        }
        let first = &reply.tasks[0];
        if t.parent_task_id != first.parent_task_id
            || (t.parent_task_id.is_none()
                && (t.project_id, t.section_id) != (first.project_id, first.section_id))
        {
            return false;
        }
        previous = t.child_order;
    }
    true
}

fn checked_reply(ids: &[Uuid], value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    // The round trip also rejects positional arrays and missing nullable fields.
    let reply = Reply::deserialize(&value).ok()?;
    if !valid_reply(ids, &reply) || serde_json::to_value(&reply).ok()? != value {
        return None;
    }
    Some(Json(reply).into_response())
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private task reorder failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some(ids) = command(&body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_reorder_tasks($1,$2,$3)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(&ids)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) => checked_reply(&ids, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    // Do not permit a retry or schedule any push on an ambiguous commit.
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0000 | n)
    }

    #[test]
    fn request_requires_canonical_unique_ordered_ids() {
        let ids: Vec<_> = (0..1000).map(id).collect();
        let raw = |value: Value| serde_json::to_vec(&value).unwrap();
        let valid = raw(json!({"taskIds":ids}));
        assert!(valid.len() <= 40_960);
        assert_eq!(command(&valid).unwrap(), ids);
        let first = ids[0];
        let mut too_many = ids;
        too_many.push(id(1000));
        for invalid in [
            json!({"taskIds":too_many}),
            json!({"taskIds":[]}),
            json!({"taskIds":[first,first]}),
            json!({"taskIds":[Uuid::max().to_string().to_uppercase()]}),
            json!({"taskIds":["invalid"]}),
            json!({"taskIds":[first],"userId":"other"}),
            json!([[first]]),
        ] {
            assert!(command(&raw(invalid)).is_none());
        }
        assert!(
            command(format!(r#"{{"taskIds":["{first}"],"taskIds":["{first}"]}}"#).as_bytes())
                .is_none()
        );
    }

    #[test]
    fn partial_order_allows_omitted_siblings_only_after_the_prefix() {
        let first = id(1);
        let sibling = id(2);
        let row = json!({
          "id":sibling,"projectId":id(3),"sectionId":null,"parentTaskId":null,
          "content":"a","description":"","priority":1,"labels":[],
          "due":null,"duration":null,"deadline":null,
          "childOrder":2,"dayOrder":-1,"isCollapsed":false,"isUncompletable":false,
          "checked":false,"completedAt":null,"createdAt":"2026-01-01T00:00:00.000Z",
          "updatedAt":"2026-01-01T00:00:00.000Z","version":2,"commentCount":0,
          "subtasks":{"total":1,"done":0}
        });
        let check = |v| checked_reply(&[first], v);
        assert_eq!(check(json!({"tasks":[row]})).unwrap().status(), 200);
        assert_eq!(check(json!({"tasks":[]})).unwrap().status(), 200);
        assert_eq!(check(json!({"code":"not_found"})).unwrap().status(), 404);
        assert_eq!(
            check(json!({"code":"unexecuted"})).unwrap().headers()["x-kamille-write"],
            "unexecuted"
        );
        assert!(check(json!({"code":"unexecuted","tasks":[]})).is_none());
        assert!(check(json!({"tasks":[row,row]})).is_none());
        for (key, value) in [
            ("childOrder", json!(1)),
            ("id", json!(first)),
            ("commentCount", json!(1)),
            ("userId", json!("other")),
        ] {
            let mut invalid = row.clone();
            invalid[key] = value;
            assert!(check(json!({"tasks":[invalid]})).is_none());
        }
    }
}
