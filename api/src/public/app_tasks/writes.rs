use super::*;
use crate::{nutrition::js_trim, parse_uuid};
use axum::routing::{delete, patch, post, put};
use serde_json::{Map, Value};
use std::collections::HashSet;
use uuid::Uuid;
mod answer;
mod lists;
mod phone;
type Fields = Map<String, Value>;

// The action is bound by the matched method and route, never by a field
// in the mobile request. Deletes and undo have a key but no JSON schema.
pub(super) fn routes() -> Router<PgPool> {
    let mut routes = Router::new();
    for (path, add, edit, remove) in [
        (
            "/api/v1/tasks",
            "tasks.addTask",
            "tasks.editTask",
            "tasks.removeTask",
        ),
        (
            "/api/v1/tasks/projects",
            "tasks.addProject",
            "tasks.editProject",
            "tasks.removeProject",
        ),
        (
            "/api/v1/tasks/sections",
            "tasks.addSection",
            "tasks.editSection",
            "tasks.removeSection",
        ),
        (
            "/api/v1/tasks/labels",
            "tasks.addLabel",
            "tasks.editLabel",
            "tasks.removeLabel",
        ),
        (
            "/api/v1/tasks/filters",
            "tasks.addFilter",
            "tasks.editFilter",
            "tasks.removeFilter",
        ),
    ] {
        routes = routes
            .route(path, post(write::<true>).layer(Extension(add)))
            .route(
                &format!("{path}/{{id}}"),
                patch(write::<true>).layer(Extension(edit)),
            )
            .route(
                &format!("{path}/{{id}}"),
                delete(write::<false>).layer(Extension(remove)),
            );
    }
    for (path, action) in [
        ("/api/v1/tasks/{id}/complete", "tasks.completeTask"),
        ("/api/v1/tasks/{id}/reopen", "tasks.reopenTask"),
        ("/api/v1/tasks/{id}/reschedule", "tasks.rescheduleTask"),
        ("/api/v1/tasks/{id}/duplicate", "tasks.duplicateTask"),
        ("/api/v1/tasks/{id}/comments", "tasks.addComment"),
        (
            "/api/v1/tasks/reschedule-overdue",
            "tasks.rescheduleOverdue",
        ),
        ("/api/v1/tasks/reorder", "tasks.reorderTasks"),
        ("/api/v1/tasks/reorder-day", "tasks.reorderDay"),
        ("/api/v1/tasks/bulk", "tasks.bulkTasks"),
    ] {
        routes = routes.route(path, post(write::<true>).layer(Extension(action)));
    }
    routes
        .route(
            "/api/v1/tasks/{id}/comments/{commentId}",
            patch(write::<true>).layer(Extension("tasks.editComment")),
        )
        .route(
            "/api/v1/tasks/{id}/comments/{commentId}",
            delete(write::<false>).layer(Extension("tasks.removeComment")),
        )
        .route(
            "/api/v1/tasks/completions/{id}/undo",
            post(write::<false>).layer(Extension("tasks.undoCompletion")),
        )
        .route(
            "/api/v1/tasks/view-options",
            put(write::<true>).layer(Extension("tasks.saveTaskViewOptions")),
        )
        .route(
            "/api/v1/tasks/productivity/goals",
            patch(write::<true>).layer(Extension("tasks.editGoals")),
        )
}

fn priority(value: &Value) -> Option<Value> {
    let n = value.as_u64().filter(|n| (1..=4).contains(n))?;
    Some(json!(5 - n))
}

fn target_ids(raw: &Value, max: usize) -> Option<Value> {
    let ids = raw.as_array()?;
    if !(1..=max).contains(&ids.len()) {
        return None;
    }
    let mut seen = HashSet::new();
    let mut targets = Vec::with_capacity(ids.len());
    for raw in ids {
        let id = parse_uuid(raw.as_str()?)?;
        if seen.insert(id) {
            targets.push(id);
        }
    }
    Some(json!(targets))
}

async fn write<const BODY: bool>(
    State(reader): State<PgPool>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    Extension(action): Extension<&'static str>,
    Path(params): Path<Params>,
    input: AppInput<true, BODY>,
) -> Response {
    let Some(writer) = writer else {
        return unavailable();
    };
    let Some((key, hash)) = &input.receipt else {
        return unavailable();
    };
    if matches!(
        action,
        "tasks.addComment" | "tasks.editComment" | "tasks.removeComment"
    ) {
        let Some(task) = params.get("id").and_then(|v| parse_uuid(v)) else {
            return crate::mobile::not_found("Task not found.");
        };
        let comment = if action == "tasks.addComment" {
            None
        } else {
            let Some(id) = params.get("commentId").and_then(|v| parse_uuid(v)) else {
                return crate::mobile::not_found("Comment not found.");
            };
            Some(id)
        };
        let content = input
            .fields
            .get("content")
            .and_then(Value::as_str)
            .map(js_trim)
            .unwrap_or("");
        if BODY && !(1..=15000).contains(&content.encode_utf16().count()) {
            return super::super::input::invalid(true, "content", "must be 1 to 15000 characters");
        }
        let thread = task_routes::comments::Thread {
            db: &writer,
            user: &user.id,
            task,
            comment,
            receipt: Some((*key, hash)),
        };
        return thread
            .write(
                if !BODY {
                    "delete"
                } else if comment.is_some() {
                    "edit"
                } else {
                    "add"
                },
                content,
                None,
            )
            .await
            .unwrap_or_else(|e| e);
    }
    if matches!(action, "tasks.addFilter" | "tasks.editFilter")
        && let Some(q) = input.fields.get("query").and_then(Value::as_str)
        && let Err(message) = crate::filter_reads::validate(js_trim(q))
    {
        return super::super::input::invalid(true, "query", &message);
    }
    if let Some(kind) = phone::kind(action) {
        return phone::write(
            &reader,
            &writer,
            &user,
            action,
            kind,
            params.get("id").map(String::as_str),
            &input,
        )
        .await
        .unwrap_or_else(|e| e);
    }
    lists::write(
        &reader,
        &writer,
        &user,
        action,
        params.get("id").map(String::as_str),
        &input,
    )
    .await
    .unwrap_or_else(|e| e)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_order_and_deduplicates_uuid_case_after_enforcing_the_list_limit() {
        let id = Uuid::new_v4();
        let other = Uuid::new_v4();
        let ids = json!([id, other, id.to_string().to_uppercase()]);
        assert_eq!(target_ids(&ids, 3), Some(json!([id, other])));
        assert_eq!(target_ids(&ids, 2), None);
    }
    #[test]
    fn id_and_priority_are_mobile_values() {
        assert!(phone::uuid(&json!("10000000-0000-5000-8000-000000000001")).is_err());
        assert!(phone::uuid(&json!(Uuid::new_v4())).is_ok());
        assert_eq!(priority(&json!(1)), Some(json!(4)));
        assert_eq!(priority(&json!(5)), None);
    }
}
