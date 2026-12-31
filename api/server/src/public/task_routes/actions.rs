//! Batch targets are selected and locked by the restricted writer. Only the
//! server supplies repeat calculations, while the transaction is still open.
use super::*;
use crate::{
    database::PREPARE,
    public::app_tasks::quick::repeat,
    task_order_mutations::{Task, valid_snapshot},
};
use chrono::NaiveTime;
use serde::Deserialize;

fn valid(value: &Value) -> bool {
    Task::deserialize(value).is_ok_and(|task| {
        valid_snapshot(&task) && serde_json::to_value(task).ok().as_ref() == Some(value)
    })
}

pub(in crate::public) fn error(data: &Value) -> Response {
    let code = data["code"].as_str().unwrap_or_default();
    let (status,msg)=match code{
        "completion_not_found"=>return missing(Op::Undo),
        "latest"=>(StatusCode::CONFLICT,"Only the latest completion can be undone"),
        "already_open"=>(StatusCode::CONFLICT,"This task is already open"),
        "pushed"=>(StatusCode::CONFLICT,"Todoist already has this completion, so undo it in Todoist"),
        "date_changed"=>(StatusCode::CONFLICT,"This task's date changed since it was completed, so it can't be undone"),
        "too_many"=>(StatusCode::BAD_REQUEST,"This task has more than 200 open subtasks, too many to duplicate"),
        "too_many_labels"=>(StatusCode::BAD_REQUEST,"A task can have at most 30 labels"),
        "mixed"=>(StatusCode::BAD_REQUEST,"Only tasks in the same list can be reordered"),
        "id_taken"=>(StatusCode::CONFLICT,"This task ID is already in use"),
        "task_limit"|"label_limit"=>return local::plan_limit(code,data),
        "unreadable"=>return (StatusCode::UNPROCESSABLE_ENTITY,Json(json!({"error":format!("Kamille can't read the repeat rule \"{}\" yet",data["rule"].as_str().unwrap_or_default())}))).into_response(),
        _=>return local::refused(code),
    };
    (status, Json(json!({"error":msg}))).into_response()
}

pub(in crate::public) fn calculate(set: &Value, d: &Value) -> Result<Value, Response> {
    let mut rules = json!({});
    for (id, due) in set.as_object().ok_or_else(unavailable)? {
        if d["action"] == "complete" {
            let today = d
                .get("today")
                .unwrap_or(&due["today"])
                .as_str()
                .and_then(|s| web_date(s).ok())
                .map(repeat::local_day)
                .ok_or_else(unavailable)?;
            let now = d
                .get("now")
                .unwrap_or(&due["now"])
                .as_str()
                .and_then(|s| s.get(..5))
                .and_then(|s| NaiveTime::parse_from_str(s, "%H:%M").ok())
                .ok_or_else(unavailable)?;
            if let Ok(next) = repeat::advance(due, today, now) {
                rules[id] = next;
            }
        } else {
            let day = d["date"]
                .as_str()
                .and_then(|s| web_date(s).ok())
                .ok_or_else(unavailable)?;
            rules[id] = repeat::rescheduled(due, day);
        }
    }
    Ok(rules)
}

pub(super) async fn run(
    db: &PgPool,
    user: &str,
    kind: &str,
    target: Option<Uuid>,
    mut data: Value,
) -> Result<Response, Response> {
    let fail = |e| ApiError::database(e, "Failed to update tasks").into_response();
    let mut tx = db.begin().await.map_err(fail)?;
    let mut reply = Value::Null;
    for _ in 0..2 {
        reply = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_task_actions($1,$2,$3,$4,$5)",
        )
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(kind)
        .bind(target)
        .bind(&data)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(fail)?;
        let Some(set) = reply.get("calculate") else {
            break;
        };
        data["rules"] = calculate(set, &data)?;
    }
    if reply.get("code").is_some() {
        return Err(error(&reply));
    }
    let mut status = StatusCode::OK;
    match kind {
        "duplicate" | "undo" if valid(&reply["task"]) => {
            if reply["created"] == true {
                status = StatusCode::CREATED;
            }
            reply = json!({"task":reply["task"]});
        }
        "reorder" | "reschedule"
            if reply["tasks"]
                .as_array()
                .is_some_and(|tasks| tasks.iter().all(valid)) => {}
        "bulk" if reply["done"].is_u64() => {
            if !reply["firstError"].is_null() {
                let bytes = to_bytes(error(&reply["firstError"]).into_body(), 4096)
                    .await
                    .map_err(|_| unavailable())?;
                reply["error"] = serde_json::from_slice::<Value>(&bytes)
                    .map_err(|_| unavailable())?["error"]
                    .clone();
            }
            reply
                .as_object_mut()
                .ok_or_else(unavailable)?
                .remove("firstError");
        }
        _ => return Err(unavailable()),
    }
    tx.commit().await.map_err(fail)?;
    Ok((status, Json(reply)).into_response())
}
