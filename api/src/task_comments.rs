//! Todoist writes. Only the gateway can make a provider call. Authorize
//! it first, then accept just the normalized, attachment-free comment fields.
//! From the app those come with the key of the request, for its receipt.
use crate::{
    database::PREPARE,
    mobile_task_mutations::{self, Expected},
    mutations::mobile_key,
    pagination::is_timestamp,
    parse_uuid,
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, patch, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) const LIMIT: usize = 131_072;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/{id}/comments", post(write))
        .route("/api/tasks/{id}/comments/{commentId}", patch(write))
        .route("/api/tasks/{id}/comments/{commentId}", delete(write))
        .route("/api/tasks/karma", patch(write))
        .route("/api/v1/tasks/{id}/comments", post(write))
        .route("/api/v1/tasks/{id}/comments/{commentId}", patch(write))
        .route("/api/v1/tasks/{id}/comments/{commentId}", delete(write))
        .route("/api/v1/tasks/productivity/goals", patch(write))
        .layer(DefaultBodyLimit::max(LIMIT))
}
#[derive(Deserialize, Serialize)]
#[serde(
    tag = "phase",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Command {
    Admit {},
    Save {
        account_id: Uuid,
        id: String,
        item_id: String,
        content: String,
        posted_uid: Option<String>,
        posted_at: String,
        #[serde(default, skip_serializing)]
        key: Option<String>,
        #[serde(default, skip_serializing)]
        hash: Option<String>,
    },
    Forget {
        account_id: Uuid,
    },
}

pub(crate) fn goals(body: &[u8]) -> Option<Value> {
    let fields = serde_json::from_slice::<serde_json::Map<String, Value>>(body).ok()?;
    let mut args = json!({});
    for (name, value) in fields {
        match name.as_str() {
            "dailyGoal" if value.as_u64()? <= 1000 => args["daily_goal"] = value,
            "weeklyGoal" if value.as_u64()? <= 10000 => args["weekly_goal"] = value,
            "vacationMode" => args["vacation_mode"] = json!(u8::from(value.as_bool()?)),
            "karmaDisabled" => args["karma_disabled"] = json!(u8::from(value.as_bool()?)),
            "daysOff" => {
                let mut days = Vec::<u8>::deserialize(value).ok()?;
                if days.len() > 7 || days.iter().any(|d| !(1..=7).contains(d)) {
                    return None;
                }
                days.sort_unstable();
                days.dedup();
                args["ignore_days"] = json!(days);
            }
            _ => return None,
        }
    }
    Some(args)
}

struct Plan {
    action: &'static str,
    task: Option<Uuid>,
    comment: Option<Uuid>,
    command: Command,
    goals: Option<Value>,
    receipt: Option<(Uuid, String)>,
}
fn plan(method: Method, path: &str, body: &[u8]) -> Option<Plan> {
    let (mobile, path) = match path.strip_prefix("/api/v1/tasks/") {
        Some(rest) => (true, rest),
        None => (false, path.strip_prefix("/api/tasks/")?),
    };
    let parts = path.split('/').collect::<Vec<_>>();
    let settings: &[&str] = if mobile {
        &["productivity", "goals"]
    } else {
        &["karma"]
    };
    let (action, task, comment) = match (method, parts.as_slice()) {
        (Method::PATCH, path) if path == settings => {
            return Some(Plan {
                action: "karma",
                task: None,
                comment: None,
                command: Command::Admit {},
                goals: Some(goals(body)?),
                receipt: None,
            });
        }
        (Method::POST, [task, "comments"]) => ("add", parse_uuid(task)?, None),
        (Method::PATCH, [task, "comments", id]) => {
            ("edit", parse_uuid(task)?, Some(parse_uuid(id)?))
        }
        (Method::DELETE, [task, "comments", id]) => {
            ("delete", parse_uuid(task)?, Some(parse_uuid(id)?))
        }
        _ => return None,
    };
    let command = serde_json::from_slice(body).ok()?;
    let mut receipt = None;
    match &command {
        Command::Admit {} => (),
        Command::Forget { .. } if comment.is_some() => (),
        Command::Save {
            id,
            item_id,
            content,
            posted_at,
            posted_uid,
            key,
            hash,
            ..
        } if action != "delete"
            && !id.is_empty()
            && !item_id.is_empty()
            && ![id, item_id, content, posted_at]
                .iter()
                .any(|s| s.contains('\0'))
            && !posted_uid.as_ref().is_some_and(|s| s.contains('\0'))
            && content.encode_utf16().count() <= 15000
            && posted_at.ends_with('Z')
            && is_timestamp(posted_at) =>
        {
            receipt = match (key, hash) {
                (Some(key), Some(hash)) if mobile => Some((mobile_key(key, hash)?, hash.clone())),
                (None, None) if !mobile => None,
                _ => return None,
            };
        }
        _ => return None,
    }
    Some(Plan {
        action,
        task: Some(task),
        comment,
        command,
        goals: None,
        receipt,
    })
}

fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({"code":code}))).into_response()
}
fn receipt(plan: &Plan, result: Value) -> Option<Response> {
    if result.as_object()?.len() != 1 {
        return None;
    }
    if let Some(code) = result.get("code") {
        let code = code.as_str()?;
        let status = match code {
            "task_not_found" | "comment_not_found" => StatusCode::NOT_FOUND,
            "not_mine" => StatusCode::FORBIDDEN,
            "not_connected" | "reconnect" | "not_synced" => StatusCode::CONFLICT,
            _ => return None,
        };
        return Some(error(status, code));
    }
    if matches!(plan.command, Command::Admit {}) {
        let account = parse_uuid(result["accountId"].as_str()?)?;
        if let Some(args) = &plan.goals {
            if args.as_object()?.is_empty() {
                return Some(error(StatusCode::BAD_REQUEST, "empty"));
            }
            return Some(Json(json!({"accountId":account,"args":args})).into_response());
        }
        return Some(Json(json!({"accountId":account})).into_response());
    }
    let id = parse_uuid(result["id"].as_str()?)?;
    if plan.comment.is_some_and(|expected| expected != id) {
        return None;
    }
    Some(Json(json!({"id":id})).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(plan) = plan(method, uri.path(), &body) else {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let failed = || error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error");
    if let Some((key, hash)) = plan.receipt {
        let Ok(mut data) = serde_json::to_value(&plan.command) else {
            return failed();
        };
        data["commentId"] = json!(plan.comment);
        let command = mobile_task_mutations::Command {
            action: if plan.comment.is_some() {
                "edit_comment"
            } else {
                "add_comment"
            },
            target: plan.task,
            data,
            key,
            hash,
            expected: Expected::Comment(plan.comment),
        };
        return mobile_task_mutations::execute(pool, v, command).await;
    }
    let Ok(mut tx) = pool.begin().await else {
        return failed();
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_task_comments($1,$2,$3,$4,$5,$6)",
    )
    .bind(v.user_id)
    .bind(v.operation_id)
    .bind(plan.action)
    .bind(plan.task)
    .bind(plan.comment)
    .bind(sqlx::types::Json(&plan.command))
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => receipt(&plan, value),
        Err(e) if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("K0001") => {
            return error(StatusCode::CONFLICT, "replay");
        }
        Err(_) => None,
    };
    let Some(reply) = reply else { return failed() };
    if tx.commit().await.is_err() {
        return failed();
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_bind_task_and_comment_and_limit_mutations() {
        let id = "402d9165-5862-47ca-b718-0e2e4c68391e";
        let base = format!("/api/tasks/{id}/comments");
        let detail = format!("{base}/{id}");
        let admit = br#"{"phase":"admit"}"#;
        let save=json!({"phase":"save","accountId":id,"id":"comment","itemId":"task","content":"text","postedAt":"2026-12-01T12:00:00.000Z"}).to_string();
        assert!(plan(Method::POST, &base, save.as_bytes()).is_some());
        assert!(plan(Method::DELETE, &detail, save.as_bytes()).is_none());
        assert!(plan(Method::POST, &base, br#"{"phase":"admit","userId":"bad"}"#).is_none());
        assert!(plan(Method::PATCH, &base, admit).is_none());
        let p = plan(Method::PATCH, &detail, save.as_bytes()).unwrap();
        assert!(receipt(&p, json!({"id":id})).is_some());
        assert!(receipt(&p, json!({"id":Uuid::nil()})).is_none());
        assert!(receipt(&p, json!({"id":id,"remoteId":"private"})).is_none());
    }
    #[test]
    fn the_app_saves_with_its_key_and_the_website_without() {
        let id = "402d9165-5862-47ca-b718-0e2e4c68391e";
        let mut save = json!({"phase":"save","accountId":id,"id":"comment","itemId":"task","content":"text","postedUid":null,"postedAt":"2026-12-01T12:00:00.000Z"});
        let read = |path: &str, body: &Value| plan(Method::POST, path, body.to_string().as_bytes());
        let (web, app) = (
            format!("/api/tasks/{id}/comments"),
            format!("/api/v1/tasks/{id}/comments"),
        );
        assert!(read(&web, &save).unwrap().receipt.is_none());
        assert!(read(&app, &save).is_none());
        assert!(read(&app, &json!({"phase":"admit"})).is_some());
        save["key"] = json!(id);
        assert!(read(&app, &save).is_none());
        save["hash"] = json!("a9".repeat(32));
        assert!(read(&web, &save).is_none());
        let saved = read(&app, &save).unwrap();
        assert_eq!(saved.receipt.unwrap().1, "a9".repeat(32));
        let sent = serde_json::to_value(saved.command).unwrap();
        assert!(sent.get("key").is_none() && sent.get("hash").is_none());
        save["hash"] = json!("short");
        assert!(read(&app, &save).is_none());
        let goals = br#"{"dailyGoal":3}"#;
        assert!(plan(Method::PATCH, "/api/v1/tasks/productivity/goals", goals).is_some());
        assert!(plan(Method::PATCH, "/api/v1/tasks/karma", goals).is_none());
        assert!(plan(Method::PATCH, "/api/tasks/productivity/goals", goals).is_none());
    }
    #[test]
    fn prepares_only_supplied_goal_settings() {
        assert_eq!(
            goals(
                br#"{"daysOff":[7,1,7],"dailyGoal":0,"karmaDisabled":false,"vacationMode":true}"#
            ),
            Some(json!({"ignore_days":[1,7],"daily_goal":0,"karma_disabled":0,"vacation_mode":1}))
        );
        for body in [
            r#"{"daysOff":[0]}"#,
            r#"{"weeklyGoal":10001}"#,
            r#"{"userId":"other"}"#,
        ] {
            assert!(goals(body.as_bytes()).is_none());
        }
    }
}
