//! Task writes from the app. One function makes the change through the
//! website's SQL and stores the receipt with it, so a retry on either service
//! finds it. Bun reads the tasks for the answer.
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

/// What a receipt has to say, whichever service stored it.
pub(crate) enum Expected {
    Comment(Option<Uuid>),
}

pub(crate) struct Command {
    pub(crate) action: &'static str,
    pub(crate) target: Option<Uuid>,
    pub(crate) data: Value,
    pub(crate) key: Uuid,
    pub(crate) hash: String,
    pub(crate) expected: Expected,
}

fn canonical(raw: &str) -> Option<Uuid> {
    parse_uuid(raw).filter(|id| id.to_string() == raw)
}

fn valid_result(expected: &Expected, result: &Value) -> bool {
    let id = |name: &str| {
        result
            .get(name)
            .and_then(Value::as_str)
            .and_then(canonical)
            .filter(|id| result == &json!({name: id}))
    };
    match expected {
        Expected::Comment(comment) => {
            id("commentId").is_some_and(|id| comment.is_none_or(|expected| expected == id))
        }
    }
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if let Some(code) = value.get("code") {
        if value != json!({"code":code}) {
            return None;
        }
        return (code == "unexecuted").then(|| {
            (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
        });
    }
    let status = if cmd.action == "add_comment" {
        201
    } else {
        200
    };
    let result = value.get("result")?;
    let replayed = value.get("replayed")?.as_bool()?;
    (valid_result(&cmd.expected, result)
        && value == json!({"status":status,"result":result,"replayed":replayed}))
    .then(|| Json(value).into_response())
}

pub(crate) fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private mobile task write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

pub(crate) async fn execute(pool: PgPool, verified: VerifiedWrite, cmd: Command) -> Response {
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_mobile_task($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.target)
    .bind(&cmd.data)
    .bind(cmd.key)
    .bind(&cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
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
    // The claim stays with a handoff. An uncertain commit is never one.
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}
