//! Task writes from the app. One function makes the change through the
//! website's SQL and stores the receipt with it, so a retry on either service
//! finds it. Bun reads the tasks for the answer.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

use crate::{
    database::PREPARE, mutations::mobile_key, parse_uuid, training_week::web_date,
    write_auth::VerifiedWrite,
};

/// The largest list is the 1000 IDs of a reorder.
pub(crate) const LIMIT: usize = 40_960;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/tasks/reorder", post(write))
        .route("/api/v1/tasks/reorder-day", post(write))
        .route("/api/v1/tasks/reschedule-overdue", post(write))
        .route("/api/v1/tasks/bulk", post(write))
        .route("/api/v1/tasks/{id}/duplicate", post(write))
        .route("/api/v1/tasks/{id}/reschedule", post(write))
        .route("/api/v1/tasks/completions/{id}/undo", post(write))
        .layer(DefaultBodyLimit::max(LIMIT))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    key: String,
    hash: String,
    data: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct List {
    task_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Overdue {
    task_ids: Vec<String>,
    today: String,
    date: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Bulk {
    task_ids: Vec<String>,
    action: String,
    fields: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Move {
    project_id: String,
    section_id: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Copy {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reschedule {
    version: i32,
    date: Value,
}

/// What a receipt has to say, whichever service stored it.
pub(crate) enum Expected {
    Task(Uuid),
    /// A completion's task is not in the request.
    AnyTask,
    /// Moved siblings that the request left out are in it too.
    Order,
    Overdue(Vec<Uuid>),
    Bulk(usize),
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

// Serde also reads a struct from a positional array.
fn object<T: DeserializeOwned>(value: Value) -> Option<T> {
    value
        .is_object()
        .then(|| serde_json::from_value(value))?
        .ok()
}

fn canonical(raw: &str) -> Option<Uuid> {
    parse_uuid(raw).filter(|id| id.to_string() == raw)
}

fn list(raw: &[String], most: usize) -> Option<Vec<Uuid>> {
    if !(1..=most).contains(&raw.len()) {
        return None;
    }
    let mut seen = HashSet::new();
    raw.iter()
        .map(|id| canonical(id).filter(|id| seen.insert(*id)))
        .collect()
}

// Null clears the date. Serde refuses a missing one.
fn day(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(|s| web_date(s).is_ok())
}

fn bulk(input: &Bulk) -> bool {
    let fields = &input.fields;
    let only =
        |name: &str| fields.as_object().is_some_and(|f| f.len() == 1) && fields.get(name).is_some();
    match input.action.as_str() {
        "date" | "deadline" => only("date") && day(&fields["date"]),
        "priority" => only("priority") && matches!(fields["priority"].as_u64(), Some(1..=4)),
        "move" => object::<Move>(fields.clone()).is_some_and(|to| {
            canonical(&to.project_id).is_some()
                && (to.section_id.is_null() || to.section_id.as_str().and_then(canonical).is_some())
        }),
        "complete" | "delete" => fields == &json!({}),
        _ => false,
    }
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Envelope { key, hash, data } = serde_json::from_slice(body).ok()?;
    let key = mobile_key(&key, &hash)?;
    let parts = uri
        .path()
        .strip_prefix("/api/v1/tasks/")?
        .split('/')
        .collect::<Vec<_>>();
    let sent = data.clone();
    let (action, target, expected) = match parts.as_slice() {
        ["reorder"] => {
            list(&object::<List>(sent)?.task_ids, 1000)?;
            ("reorder", None, Expected::Order)
        }
        ["reorder-day"] => {
            list(&object::<List>(sent)?.task_ids, 500)?;
            ("reorder_day", None, Expected::Order)
        }
        ["reschedule-overdue"] => {
            let input: Overdue = object(sent)?;
            if !day(&input.date) || web_date(&input.today).is_err() {
                return None;
            }
            (
                "overdue",
                None,
                Expected::Overdue(list(&input.task_ids, 500)?),
            )
        }
        ["bulk"] => {
            let input: Bulk = object(sent)?;
            let ids = list(&input.task_ids, 100)?;
            if !bulk(&input) {
                return None;
            }
            ("bulk", None, Expected::Bulk(ids.len()))
        }
        ["completions", id, "undo"] => {
            if data != json!({}) {
                return None;
            }
            ("undo", Some(parse_uuid(id)?), Expected::AnyTask)
        }
        [id, "duplicate"] => {
            let copy = canonical(&object::<Copy>(sent)?.id)?;
            ("duplicate", Some(parse_uuid(id)?), Expected::Task(copy))
        }
        [id, "reschedule"] => {
            let input: Reschedule = object(sent)?;
            if !day(&input.date) || !(1..i32::MAX).contains(&input.version) {
                return None;
            }
            let id = parse_uuid(id)?;
            ("reschedule", Some(id), Expected::Task(id))
        }
        _ => return None,
    };
    Some(Command {
        action,
        target,
        data,
        key,
        hash,
        expected,
    })
}

fn unique(value: &Value) -> Option<Vec<Uuid>> {
    let mut seen = HashSet::new();
    value
        .as_array()?
        .iter()
        .map(|id| canonical(id.as_str()?).filter(|id| seen.insert(*id)))
        .collect()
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
        Expected::Task(task) => id("taskId") == Some(*task),
        Expected::AnyTask => id("taskId").is_some(),
        Expected::Comment(comment) => {
            id("commentId").is_some_and(|id| comment.is_none_or(|expected| expected == id))
        }
        Expected::Order => {
            unique(&result["taskIds"]).is_some_and(|ids| result == &json!({"taskIds": ids}))
        }
        Expected::Overdue(asked) => unique(&result["taskIds"]).is_some_and(|ids| {
            ids.iter().all(|id| asked.contains(id))
                && result == &json!({"taskIds": ids, "skipped": asked.len() - ids.len()})
        }),
        Expected::Bulk(total) => valid_bulk(*total, result).is_some(),
    }
}

fn valid_bulk(total: usize, result: &Value) -> Option<()> {
    let number = |name: &str| usize::try_from(result[name].as_u64()?).ok();
    let (changed, skipped) = (number("changed")?, number("skipped")?);
    let (kept, failed) = (number("subtasksKept")?, number("failed")?);
    let completions = unique(&result["completionIds"])?;
    let message = &result["message"];
    (changed
        .checked_add(skipped)?
        .checked_add(kept)?
        .checked_add(failed)?
        == total
        && completions.len() <= changed
        && (failed == 0) == message.is_null()
        && (message.is_null() || message.is_string())
        && result.as_object()?.len() == 6)
        .then_some(())
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if let Some(code) = value.get("code") {
        if value != json!({"code":code}) {
            return None;
        }
        let status = match (code.as_str()?, cmd.action) {
            ("unexecuted", _) => {
                return Some(
                    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
                );
            }
            ("not_found", "reschedule" | "duplicate" | "reorder" | "reorder_day")
            | ("project_not_found", "duplicate" | "bulk")
            | ("section_not_found", "bulk")
            | ("completion_not_found" | "task_not_found", "undo") => StatusCode::NOT_FOUND,
            ("not_latest" | "already_open" | "date_changed", "undo") => StatusCode::CONFLICT,
            _ => return None,
        };
        return Some((status, Json(value)).into_response());
    }
    let status = if matches!(cmd.action, "duplicate" | "add_comment") {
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

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    match command(&uri, &body) {
        Some(cmd) => execute(pool, verified, cmd).await,
        None => failure(Some("22023")),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "FF697A08-2161-409C-B385-EB8BD2B5D294";
    const TODAY: &str = "2026-12-28";

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0000 | n)
    }

    fn parse(path: &str, data: Value) -> Option<Command> {
        let body = json!({"key":KEY,"hash":"a9".repeat(32),"data":data});
        let uri = format!("/api/v1/tasks/{path}?timeZone=UTC")
            .parse()
            .unwrap();
        command(&uri, body.to_string().as_bytes())
    }

    #[test]
    fn the_path_names_the_action_and_the_target() {
        let first = id(1);
        let upper = first.to_string().to_uppercase();
        for (path, data, action, target) in [
            (
                "reorder".into(),
                json!({"taskIds":[first]}),
                "reorder",
                None,
            ),
            (
                "reorder-day".into(),
                json!({"taskIds":[first]}),
                "reorder_day",
                None,
            ),
            (
                "reschedule-overdue".into(),
                json!({"taskIds":[first],"today":TODAY,"date":null}),
                "overdue",
                None,
            ),
            (
                "bulk".into(),
                json!({"taskIds":[first],"action":"delete","fields":{}}),
                "bulk",
                None,
            ),
            (
                format!("{upper}/duplicate"),
                json!({"id":id(2)}),
                "duplicate",
                Some(first),
            ),
            (
                format!("{upper}/reschedule"),
                json!({"version":1,"date":TODAY}),
                "reschedule",
                Some(first),
            ),
            (
                format!("completions/{upper}/undo"),
                json!({}),
                "undo",
                Some(first),
            ),
        ] {
            let path: String = path;
            let cmd = parse(&path, data.clone()).unwrap();
            assert_eq!((cmd.action, cmd.target), (action, target));
            assert_eq!(cmd.key, parse_uuid(KEY).unwrap());
            assert_eq!(cmd.data, data);
            let mut extra = data;
            extra["userId"] = json!("other");
            assert!(parse(&path, extra).is_none(), "{path}");
            assert!(parse(&path, json!([first])).is_none(), "{path}");
        }
        for path in [
            "bad/duplicate",
            "completions/bad/undo",
            "reorder/",
            "bulk/x",
        ] {
            assert!(parse(path, json!({"id":first})).is_none());
        }
        let uri = "/api/v1/tasks/reorder".parse().unwrap();
        for body in [
            json!({"key":KEY,"data":{"taskIds":[first]}}),
            json!({"key":"bad","hash":"a9".repeat(32),"data":{"taskIds":[first]}}),
            json!({"key":KEY,"hash":"A9".repeat(32),"data":{"taskIds":[first]}}),
            json!([KEY, "a9".repeat(32), {"taskIds":[first]}]),
        ] {
            assert!(command(&uri, body.to_string().as_bytes()).is_none());
        }
    }

    #[test]
    fn lists_are_canonical_unique_and_bounded() {
        let ids: Vec<_> = (0..1001).map(id).collect();
        let body = json!({"key":KEY,"hash":"a9".repeat(32),"data":{"taskIds":ids[..1000]}});
        assert!(body.to_string().len() <= LIMIT);
        for (path, most) in [("reorder", 1000), ("reorder-day", 500)] {
            assert!(parse(path, json!({"taskIds":ids[..most]})).is_some());
            assert!(parse(path, json!({"taskIds":ids[..=most]})).is_none());
            assert!(parse(path, json!({"taskIds":[]})).is_none());
            assert!(parse(path, json!({"taskIds":[ids[0],ids[0]]})).is_none());
            assert!(parse(path, json!({"taskIds":["F".repeat(32)]})).is_none());
        }
    }

    #[test]
    fn a_missing_date_is_not_a_clear() {
        let first = id(1);
        let one = format!("{first}/reschedule");
        assert!(parse(&one, json!({"version":1,"date":null})).is_some());
        assert!(parse(&one, json!({"version":1})).is_none());
        assert!(parse(&one, json!({"version":0,"date":null})).is_none());
        assert!(parse(&one, json!({"version":1,"date":"2026-02-29"})).is_none());
        let list = json!({"taskIds":[first],"today":TODAY});
        assert!(parse("reschedule-overdue", list).is_none());
        let batch = |action: &str, fields: Value| {
            parse(
                "bulk",
                json!({"taskIds":[first],"action":action,"fields":fields}),
            )
            .is_some()
        };
        for (action, fields) in [
            ("date", json!({"date":null})),
            ("deadline", json!({"date":TODAY})),
            ("priority", json!({"priority":4})),
            ("move", json!({"projectId":first,"sectionId":null})),
            ("complete", json!({})),
        ] {
            assert!(batch(action, fields));
        }
        for (action, fields) in [
            ("date", json!({})),
            ("priority", json!({"priority":5})),
            ("priority", json!({"priority":1,"date":null})),
            ("move", json!({"projectId":first})),
            ("move", json!({"projectId":first,"sectionId":"bad"})),
            ("complete", json!({"date":null})),
            ("labels", json!({})),
            ("apply_delete", json!({})),
        ] {
            assert!(!batch(action, fields), "{action}");
        }
    }

    #[test]
    fn a_receipt_answers_this_request_only() {
        let (first, second) = (id(1), id(2));
        let check = |path: &str, data: Value, status: u16, result: Value| {
            let cmd = parse(path, data).unwrap();
            checked_reply(
                &cmd,
                json!({"status":status,"result":result,"replayed":true}),
            )
            .is_some()
        };
        let copy = format!("{first}/duplicate");
        assert!(check(
            &copy,
            json!({"id":second}),
            201,
            json!({"taskId":second})
        ));
        assert!(!check(
            &copy,
            json!({"id":second}),
            200,
            json!({"taskId":second})
        ));
        assert!(!check(
            &copy,
            json!({"id":second}),
            201,
            json!({"taskId":first})
        ));
        assert!(!check(
            &copy,
            json!({"id":second}),
            201,
            json!({"taskId":second,"title":"x"})
        ));
        let late = json!({"taskIds":[first,second],"today":TODAY,"date":null});
        for (result, valid) in [
            (json!({"taskIds":[second],"skipped":1}), true),
            (json!({"taskIds":[second],"skipped":0}), false),
            (json!({"taskIds":[id(3)],"skipped":1}), false),
            (json!({"taskIds":[second,second],"skipped":0}), false),
        ] {
            assert_eq!(
                check("reschedule-overdue", late.clone(), 200, result),
                valid
            );
        }
        let done = json!({"taskIds":[first,second],"action":"complete","fields":{}});
        let result = json!({"changed":1,"skipped":0,"subtasksKept":0,"failed":1,
            "completionIds":[first],"message":"Task not found."});
        assert!(check("bulk", done.clone(), 200, result.clone()));
        for (field, value) in [
            ("changed", json!(2)),
            ("message", Value::Null),
            ("completionIds", json!([first, second])),
            ("writes", json!(1)),
        ] {
            let mut bad = result.clone();
            bad[field] = value;
            assert!(!check("bulk", done.clone(), 200, bad), "{field}");
        }
    }

    #[test]
    fn refusals_belong_to_their_action() {
        let reply = |path: &str, data: Value, code: &str| {
            checked_reply(&parse(path, data).unwrap(), json!({"code":code})).map(|r| r.status())
        };
        let undo = format!("completions/{}/undo", id(1));
        assert_eq!(
            reply(&undo, json!({}), "not_latest"),
            Some(StatusCode::CONFLICT)
        );
        assert_eq!(
            reply(&undo, json!({}), "task_not_found"),
            Some(StatusCode::NOT_FOUND)
        );
        assert_eq!(
            reply(&undo, json!({}), "unexecuted"),
            Some(StatusCode::NO_CONTENT)
        );
        assert_eq!(reply(&undo, json!({}), "archived"), None);
        let list = json!({"taskIds":[id(1)]});
        assert_eq!(
            reply("reorder", list.clone(), "not_found"),
            Some(StatusCode::NOT_FOUND)
        );
        assert_eq!(reply("reorder", list, "not_latest"), None);
    }
}
