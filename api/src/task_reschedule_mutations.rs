//! Only a validated web request can move an overdue batch. A missing date
//! must never be mistaken for an explicit command to clear the schedule.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::{Datelike, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

use crate::{
    database::PREPARE,
    parse_uuid,
    task_order_mutations::{Task, valid},
    write_auth::VerifiedWrite,
};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/reschedule", post(write))
        .layer(DefaultBodyLimit::max(20_480))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    task_ids: Vec<String>,
    today: String,
    date: Value,
}

struct Command {
    ids: Vec<Uuid>,
    today: NaiveDate,
    date: Option<NaiveDate>,
}

fn day(raw: &str) -> Option<NaiveDate> {
    let date = raw.parse::<NaiveDate>().ok()?;
    ((100..=9999).contains(&date.year()) && raw == date.to_string()).then_some(date)
}

fn command(body: &[u8]) -> Option<Command> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Input {
        task_ids,
        today,
        date,
    } = serde_json::from_slice(body).ok()?;
    if !(1..=500).contains(&task_ids.len()) {
        return None;
    }
    let mut seen = HashSet::new();
    let ids = task_ids
        .iter()
        .map(|s| {
            let id = parse_uuid(s)?;
            (id.to_string() == *s && seen.insert(id)).then_some(id)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Command {
        ids,
        today: day(&today)?,
        date: match date {
            Value::Null => None,
            Value::String(s) => Some(day(&s)?),
            _ => return None,
        },
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    tasks: Vec<Task>,
    skipped: usize,
}

fn valid_schedule(task: &Task, target: Option<&str>) -> bool {
    if task.checked || task.version < 2 || !valid(task) {
        return false;
    }
    match (&task.due, target) {
        (None, None) => true,
        (Some(due), Some(date)) if !due.is_recurring && due.date == date => {
            if let Some(time) = &due.time {
                time.len() == 5
                    && NaiveTime::parse_from_str(time, "%H:%M").is_ok()
                    && due.string == format!("{date} {time}")
            } else {
                due.timezone.is_none() && due.string == date
            }
        }
        _ => false,
    }
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let reply = Reply::deserialize(&value).ok()?;
    let mut remaining: HashSet<_> = cmd.ids.iter().copied().collect();
    let target = cmd.date.map(|day| day.to_string());
    if !reply
        .tasks
        .iter()
        .all(|t| remaining.remove(&t.id) && valid_schedule(t, target.as_deref()))
        || remaining.len() != reply.skipped
        || serde_json::to_value(&reply).ok()? != value
    {
        return None;
    }
    Some(Json(reply).into_response())
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "task reschedule failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if headers.contains_key("x-kamille-write") {
        return failure(Some("22023"));
    }
    let Some(cmd) = command(&body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_reschedule_tasks($1,$2,$3,$4,$5)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(&cmd.ids)
    .bind(cmd.today)
    .bind(cmd.date)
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
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const TODAY: &str = "2026-06-12";
    const DATE: &str = "2026-06-13";
    fn id(n: u128) -> Uuid {
        Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0000 | n)
    }
    #[test]
    fn missing_date_is_not_a_clear() {
        let first = id(0);
        let ids: Vec<_> = (0..500).map(id).collect();
        let raw = serde_json::to_vec(&json!({"taskIds":ids,"today":TODAY,"date":null})).unwrap();
        assert!(raw.len() <= 20_480);
        let batch = command(&raw).unwrap();
        assert_eq!(batch.ids, ids);
        assert_eq!(batch.date, None);
        let mut too_many = ids;
        too_many.push(id(500));
        for bad in [
            json!({"taskIds":[first],"today":TODAY}),
            json!({"taskIds":[first],"today":TODAY,"date":"2026-02-29"}),
            json!({"taskIds":[first],"today":TODAY,"date":null,"userId":"other"}),
            json!({"taskIds":[first,first],"today":TODAY,"date":null}),
            json!({"taskIds":[],"today":TODAY,"date":DATE}),
            json!({"taskIds":too_many,"today":TODAY,"date":DATE}),
            json!([[first], TODAY, null]),
        ] {
            assert!(command(bad.to_string().as_bytes()).is_none());
        }
        let duplicate =
            format!(r#"{{"taskIds":["{first}"],"today":"{TODAY}","date":"{DATE}","date":null}}"#);
        assert!(command(duplicate.as_bytes()).is_none());
    }

    #[test]
    fn receipts_account_for_exactly_the_requested_tasks() {
        let cmd = Command {
            ids: vec![id(1), id(2)],
            today: day(TODAY).unwrap(),
            date: day(DATE),
        };
        let row = json!({
          "id":id(2),"projectId":id(3),"sectionId":null,"parentTaskId":null,
          "content":"a","description":"","priority":1,"labels":[],
          "due":{"date":DATE,"string":"2026-06-13 08:07","time":"08:07","timezone":"UTC","isRecurring":false,"lang":"en"},
          "duration":null,"deadline":null,
          "childOrder":0,"dayOrder":-1,"isCollapsed":false,"isUncompletable":false,
          "checked":false,"completedAt":null,"createdAt":"2026-01-01T00:00:00.000Z",
          "updatedAt":"2026-01-01T00:00:00.000Z","version":2,"commentCount":0,
          "subtasks":{"total":1,"done":0}
        });
        let check = |v| checked_reply(&cmd, v);
        assert_eq!(
            check(json!({"tasks":[row],"skipped":1})).unwrap().status(),
            200
        );
        assert_eq!(
            check(json!({"tasks":[],"skipped":2})).unwrap().status(),
            200
        );
        assert_eq!(
            check(json!({"code":"unexecuted"})).unwrap().headers()["x-kamille-write"],
            "unexecuted"
        );
        assert!(check(json!({"tasks":[row],"skipped":0})).is_none());
        assert!(check(json!({"tasks":[row,row],"skipped":0})).is_none());
        for (name, value) in [
            ("id", json!(id(4))),
            ("due", Value::Null),
            ("version", json!(1)),
            ("userId", json!("other")),
        ] {
            let mut bad = row.clone();
            bad[name] = value;
            assert!(check(json!({"tasks":[bad],"skipped":1})).is_none());
        }
        let mut bad = row;
        bad["due"]["date"] = json!(TODAY);
        assert!(check(json!({"tasks":[bad],"skipped":1})).is_none());
    }
}
