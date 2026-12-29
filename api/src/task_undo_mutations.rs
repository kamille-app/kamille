//! Web completion undo. The signed route is the only source of the history ID.
//! Validate the same-transaction task snapshot before allowing the commit.
use crate::{
    database::PREPARE,
    parse_uuid,
    task_order_mutations::{Task, valid},
    write_auth::VerifiedWrite,
};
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

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/completions/{id}/undo", post(write))
        .layer(DefaultBodyLimit::max(8192))
}

fn command(uri: &Uri, body: &[u8]) -> Option<Uuid> {
    if body != b"{}" {
        return None;
    }
    parse_uuid(
        uri.path()
            .strip_prefix("/api/tasks/completions/")?
            .strip_suffix("/undo")?,
    )
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Receipt {
    completion_id: Uuid,
    task: Task,
}

fn checked_reply(source: Uuid, value: Value) -> Option<Response> {
    if let Some(code) = value.get("code") {
        if value != json!({"code":code}) {
            return None;
        }
        let status = match code.as_str()? {
            "unexecuted" => {
                return Some(
                    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
                );
            }
            "completion_not_found" | "task_not_found" => StatusCode::NOT_FOUND,
            "not_latest" | "already_open" | "date_changed" => StatusCode::CONFLICT,
            _ => return None,
        };
        return Some((status, Json(value)).into_response());
    }
    let receipt = Receipt::deserialize(&value).ok()?;
    let t = &receipt.task;
    if receipt.completion_id != source
        || !valid(t)
        || t.checked
        || t.version < 2
        || serde_json::to_value(&receipt).ok()? != value
    {
        return None;
    }
    Some(Json(receipt).into_response())
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private completion undo failed"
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
    let Some(source) = command(&uri, &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_undo_completion($1,$2,$3)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(source)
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
    const ID: &str = "81a73797-650e-4850-b903-b2ac8fc4199a";
    #[test]
    fn accepts_only_the_web_completion_path_and_empty_command() {
        let uri = format!("/api/tasks/completions/{ID}/undo").parse().unwrap();
        assert_eq!(command(&uri, b"{}"), parse_uuid(ID));
        for invalid in [r#"{"owner":"other"}"#, r#"{"id":null}"#, "[]", ""] {
            assert!(command(&uri, invalid.as_bytes()).is_none());
        }
        for path in [
            format!("/api/tasks/{ID}/undo"),
            format!("/api/v1/tasks/completions/{ID}/undo"),
            "/api/tasks/completions/invalid/undo".to_owned(),
        ] {
            assert!(command(&path.parse().unwrap(), b"{}").is_none());
        }
    }
    #[test]
    fn accepts_only_an_open_versioned_snapshot_for_this_completion() {
        let id = parse_uuid(ID).unwrap();
        let valid = json!({"completionId":id,"task":{
            "id":Uuid::nil(),"projectId":Uuid::max(),"sectionId":null,"parentTaskId":null,
            "content":"undo","description":"","priority":1,"labels":[],
            "due":null,"duration":null,"deadline":null,"childOrder":1,"dayOrder":-1,
            "isCollapsed":false,"isUncompletable":false,"checked":false,"completedAt":null,
            "createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z",
            "version":2,"commentCount":0,"subtasks":{"total":1,"done":0}
        }});
        assert_eq!(
            checked_reply(id, valid.clone()).unwrap().status(),
            StatusCode::OK
        );
        assert!(checked_reply(Uuid::nil(), valid.clone()).is_none());
        for (key, value) in [
            ("checked", json!(true)),
            ("version", json!(1)),
            ("remoteId", json!("secret")),
            ("commentCount", json!(1)),
        ] {
            let mut changed = valid.clone();
            changed["task"][key] = value;
            assert!(checked_reply(id, changed).is_none());
        }
        assert!(checked_reply(id, json!({"code":"unexecuted","task":null})).is_none());
        assert!(checked_reply(id, json!({"code":"replay"})).is_none());
    }
}
