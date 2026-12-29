//! Duplicate one local task and its open descendants. SQL snapshots the
//! new root in the same transaction as sibling shifts and sync marks.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::PREPARE,
    nutrition::js_trim,
    parse_uuid,
    task_order_mutations::{Task, valid},
    write_auth::VerifiedWrite,
};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/{id}/duplicate", post(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    #[serde(default, deserialize_with = "provided")]
    client_request_id: Option<String>,
}

// Explicit null is not a valid client request ID.
fn provided<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

fn command(uri: &Uri, body: &[u8]) -> Option<(Uuid, Option<String>)> {
    let source = parse_uuid(
        uri.path()
            .strip_prefix("/api/tasks/")?
            .strip_suffix("/duplicate")?,
    )?;
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Input { client_request_id } = serde_json::from_slice(body).ok()?;
    if let Some(key) = &client_request_id
        && (js_trim(key) != key
            || key.contains('\0')
            || !(1..=128).contains(&key.encode_utf16().count()))
    {
        return None;
    }
    Some((source, client_request_id))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    task: Task,
}

fn checked_reply(source: Uuid, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if value == json!({"code":"not_found"}) || value == json!({"code":"project_not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    let reply = Reply::deserialize(&value).ok()?;
    let t = &reply.task;
    if !valid(t)
        || t.id == source
        || t.version != 1
        || t.day_order != -1
        || t.checked
        || t.subtasks.total > 200
        || t.subtasks.done != 0
        || serde_json::to_value(&reply).ok()? != value
    {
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
                "private task duplicate failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some((source, key)) = command(&uri, &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_duplicate_task($1,$2,$3,$4)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(source)
            .bind(key)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) => checked_reply(source, value),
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
    fn only_accepts_signed_source_and_optional_trimmed_id() {
        let first = id(1);
        let uri: Uri = format!("/api/tasks/{first}/duplicate").parse().unwrap();
        assert_eq!(command(&uri, b"{}"), Some((first, None)));
        assert!(command(&"/api/tasks/bad/duplicate".parse().unwrap(), b"{}").is_none());
        for body in [
            r#"[]"#,
            r#"{"clientRequestId":null}"#,
            r#"{"clientRequestId":" a"}"#,
            r#"{"clientRequestId":""}"#,
            r#"{"clientRequestId":"a","clientRequestId":"b"}"#,
            r#"{"userId":"other"}"#,
            r#"{"clientRequestId":"a\u0000"}"#,
        ] {
            assert!(command(&uri, body.as_bytes()).is_none());
        }
        let body = |n| serde_json::to_vec(&json!({"clientRequestId":"🌱".repeat(n)})).unwrap();
        assert_eq!(
            command(&uri, &body(64)),
            Some((first, Some("🌱".repeat(64))))
        );
        assert!(command(&uri, &body(65)).is_none());
    }

    #[test]
    fn requires_fresh_copy_or_exact_handoff() {
        let first = id(1);
        let sibling = id(2);
        let row = json!({
          "id":sibling,"projectId":id(3),"sectionId":null,"parentTaskId":null,
          "content":"a","description":"","priority":1,"labels":[],
          "due":null,"duration":null,"deadline":null,
          "childOrder":2,"dayOrder":-1,"isCollapsed":false,"isUncompletable":false,
          "checked":false,"completedAt":null,"createdAt":"2026-01-01T00:00:00.000Z",
          "updatedAt":"2026-01-01T00:00:00.000Z","version":1,"commentCount":0,
          "subtasks":{"total":1,"done":0}
        });

        let check = |v| checked_reply(first, v);
        assert_eq!(check(json!({"task":row})).unwrap().status(), 200);
        assert_eq!(
            check(json!({"code":"project_not_found"})).unwrap().status(),
            404
        );
        assert_eq!(
            check(json!({"code":"unexecuted"})).unwrap().headers()["x-kamille-write"],
            "unexecuted"
        );
        assert!(check(json!({"code":"unexecuted","task":row})).is_none());
        for (key, value) in [
            ("id", json!(first)),
            ("dayOrder", json!(1)),
            ("version", json!(2)),
            ("userId", json!("owner")),
            ("subtasks", json!({"done":1,"total":1})),
        ] {
            let mut bad = row.clone();
            bad[key] = value;
            assert!(check(json!({"task":bad})).is_none());
        }
    }
}
