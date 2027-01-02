//! Normalize the web schema before opening a transaction. Only typed task
//! data may enter the writer, and only a checked web snapshot may leave it.
use super::{Fields, Op, failed, invalid, missing, selected, text, time, unavailable, web_date};
use crate::public::app_tasks::quick::repeat;
use crate::{
    database::PREPARE,
    js_trim, parse_uuid,
    task_order_mutations::{Due, Task, valid_snapshot},
    write_auth::VerifiedWrite,
};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{NaiveDate, NaiveTime, Utc};
use kamille_platform::zones;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::HashSet, sync::LazyLock};
use uuid::Uuid;

fn day(v: &Value) -> bool {
    v.as_str().is_some_and(|s| web_date(s).is_ok())
}

pub(in crate::public) fn repeating(description: &str) -> bool {
    static REPEAT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(every(\s|!|$)|ev!?\s|after\s+[0-9]|(everyday|hourly|daily|weekly|biweekly|fortnightly|monthly|quarterly|yearly|annually)(?-u:\b))").unwrap()
    });
    REPEAT.is_match(
        description
            .trim_end_matches('.')
            .replace('\u{feff}', " ")
            .to_lowercase()
            .as_str(),
    )
}

fn date(v: &Value, due: bool, today: NaiveDate) -> Result<Value, Response> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    let field = if due { "due" } else { "deadline" };
    let Some(obj) = v.as_object() else {
        return Err(invalid(field, "must be a date"));
    };
    let lang = obj.get("lang").and_then(Value::as_str).unwrap_or("en");
    if obj.get("lang").is_some_and(|l| !l.is_string())
        || lang.len() != 2
        || !lang.bytes().all(|b| b.is_ascii_lowercase())
    {
        return Err(invalid(field, "must have a two-letter language"));
    }
    let mut data = json!({"date":v["date"],"lang":lang});
    if due {
        if let Some(t) = obj.get("time").filter(|t| !t.is_null()) {
            if !time(t) {
                return Err(invalid(field, "must have a valid time"));
            }
            data["time"] = json!(&t.as_str().unwrap()[..5]);
        }
        if let Some(zone) = obj.get("timezone").filter(|z| !z.is_null()) {
            if !text(zone, 1, 128) {
                return Err(invalid(field, "must be an IANA time zone"));
            }
            if data["time"].is_null() {
                return Err(invalid(field, "a time zone needs a time"));
            }
            data["timezone"] = zone.clone();
        }
        if obj.get("string").is_some_and(|s| !s.is_string()) {
            return Err(invalid(field, "must have a string"));
        }
        let description = js_trim(v["string"].as_str().unwrap_or_default());
        if description.encode_utf16().count() > 120 {
            return Err(invalid(field, "must be at most 120 characters"));
        }
        if repeating(description) {
            if obj.get("date").is_some_and(|v| !day(v)) {
                return Err(invalid(field, "must be a YYYY-MM-DD date"));
            }
            data["string"] = json!(description);
            repeat::save(&mut data, today, obj.contains_key("time")).map_err(|error| {
                (StatusCode::BAD_REQUEST, Json(json!({"error":error}))).into_response()
            })?;
        }
        data["string"] = if !description.is_empty() {
            json!(description)
        } else if let Some(t) = data["time"].as_str() {
            json!(format!("{} {t}", v["date"].as_str().unwrap_or_default()))
        } else {
            v["date"].clone()
        };
    }
    if !day(&data["date"]) {
        return Err(invalid(field, "must be a YYYY-MM-DD date"));
    }
    Ok(data)
}

/// Gives the zone of a due date the name that PostgreSQL reads as people do, because the
/// SQL that saves a task and sends it to Todoist reads the zone itself. False if there is
/// no such zone.
pub(in crate::public) async fn name_zone(pool: &PgPool, data: &mut Value) -> sqlx::Result<bool> {
    let Some(zone) = data["due"]["timezone"].as_str() else {
        return Ok(true);
    };
    let Some(name) = zones::zone_name(pool, zone).await? else {
        return Ok(false);
    };
    data["due"]["timezone"] = json!(name);
    Ok(true)
}

pub(in crate::public) fn normalized(
    action: &str,
    fields: &Fields,
    base: NaiveDate,
) -> Result<Value, Response> {
    let mut data = if action == "create" {
        Fields::new()
    } else {
        selected(fields, &["expectedVersion"])
    };
    if data
        .get("expectedVersion")
        .is_some_and(|v| !matches!(v.as_u64(), Some(1..)))
    {
        return Err(invalid("expectedVersion", "must be a positive integer"));
    }
    if action != "reopen" && fields.get("today").is_some_and(|v| !day(v)) {
        return Err(invalid("today", "must be a YYYY-MM-DD date"));
    }
    if action == "close" {
        if fields.get("now").is_some_and(|v| !time(v)) {
            return Err(invalid("now", "must be a time"));
        }
        for key in ["forever", "resetSubtasks"] {
            if fields.get(key).is_some_and(|v| !v.is_boolean()) {
                return Err(invalid(key, "must be a boolean"));
            }
        }
        data.extend(selected(fields, &["forever", "resetSubtasks"]));
    }
    if matches!(action, "close" | "reopen") {
        return Ok(Value::Object(data));
    }
    if action == "create" {
        if !fields.contains_key("content") {
            return Err(invalid("content", "must be 1 to 500 characters"));
        }
        data.extend(selected(fields, &["clientRequestId"]));
    } else {
        data.extend(selected(fields, &["checked"]));
    }
    data.extend(selected(
        fields,
        &[
            "content",
            "description",
            "priority",
            "childOrder",
            "dayOrder",
            "isCollapsed",
            "isUncompletable",
            "projectId",
            "parentTaskId",
            "sectionId",
        ],
    ));
    for (k, min, max) in [
        ("content", 1, 500),
        ("description", 0, 16000),
        ("clientRequestId", 1, 128),
    ] {
        if data.get(k).is_some_and(|s| !text(s, min, max)) {
            return Err(invalid(k, &format!("must be {min} to {max} characters")));
        }
    }
    for k in ["projectId", "parentTaskId", "sectionId"] {
        if let Some(v) = data.get(k)
            && !(k != "projectId" && v.is_null())
            && v.as_str().and_then(parse_uuid).is_none()
        {
            return Err(invalid(k, "must be a UUID"));
        }
    }
    for k in ["childOrder", "dayOrder"] {
        if data
            .get(k)
            .is_some_and(|n| !matches!(n.as_i64(), Some(-1_000_000..=1_000_000)))
        {
            return Err(invalid(
                k,
                "must be an integer between -1000000 and 1000000",
            ));
        }
    }
    for k in ["isCollapsed", "isUncompletable", "checked"] {
        if data.get(k).is_some_and(|v| !v.is_boolean()) {
            return Err(invalid(k, "must be a boolean"));
        }
    }
    if data
        .get("priority")
        .is_some_and(|v| !matches!(v.as_u64(), Some(1..=4)))
    {
        return Err(invalid("priority", "must be 1, 2, 3 or 4"));
    }
    if let Some(labels) = fields.get("labels") {
        let mut names = Vec::new();
        let mut seen = HashSet::new();
        let Some(values) = labels.as_array().filter(|a| a.len() <= 30) else {
            return Err(invalid("labels", "must be a list of at most 30 labels"));
        };
        for value in values {
            let name = js_trim(value.as_str().unwrap_or_default());
            if !(1..=60).contains(&name.encode_utf16().count())
                || name.contains(|c: char| {
                    matches!(c, '@' | '\u{feff}') || (c.is_whitespace() && c != '\u{85}')
                })
            {
                return Err(invalid("labels", "must not contain spaces or @"));
            }
            if seen.insert(name.to_lowercase()) {
                names.push(name);
            }
        }
        data.insert("labels".into(), json!(names));
    }
    for k in ["due", "deadline"] {
        if let Some(v) = fields.get(k) {
            data.insert(
                k.into(),
                date(
                    v,
                    k == "due",
                    fields
                        .get("today")
                        .and_then(Value::as_str)
                        .and_then(|s| web_date(s).ok())
                        .unwrap_or(base),
                )?,
            );
        }
    }
    if let Some(v) = fields.get("duration") {
        let duration = if v.is_null() {
            Value::Null
        } else {
            if !matches!(v["amount"].as_f64(),Some(n) if n.fract()==0. && (1.0..=100_000.0).contains(&n))
                || !matches!(v["unit"].as_str(), Some("minute" | "day"))
            {
                return Err(invalid("duration", "must be 1 to 100000 minutes or days"));
            }
            json!({"amount":v["amount"].as_f64().unwrap() as u64,"unit":v["unit"]})
        };
        data.insert("duration".into(), duration);
    }
    Ok(Value::Object(data))
}

pub(super) fn plan_limit(code: &str, reply: &Value) -> Response {
    let Some(n) = reply["amount"].as_u64() else {
        return unavailable();
    };
    let (item, suffix) = match code {
        "task_limit" => (
            "open task",
            " in a project. Complete, move or delete some to add more.",
        ),
        "project_limit" => ("active project", ". Archive or delete one to add another."),
        "section_limit" => (
            "section",
            " in a project. Archive or delete one to add another.",
        ),
        "label_limit" => ("label", " on a task."),
        _ => return unavailable(),
    };
    let plural = if n == 1 { "" } else { "s" };
    (
        StatusCode::FORBIDDEN,
        Json(json!({"error":format!("Your Todoist plan allows {n} {item}{plural}{suffix}")})),
    )
        .into_response()
}

pub(super) fn refused(code: &str) -> Response {
    let message=match code{
        "not_found"=>return missing(Op::Task),
        "project_not_found"=>return missing(Op::Project),
        "section_not_found"=>return missing(Op::Section),
        "version_conflict"=>return (StatusCode::CONFLICT,Json(json!({"code":"version_conflict","error":"This changed since you loaded it. Refresh and try again."}))).into_response(),
        "self_parent"=>"A task can't be its own subtask",
        "cycle"=>"A task can't move under its own subtask",
        "archived"=>"That project is archived",
        "parent_project"=>"A subtask must be in its parent's project",
        "section_project"=>"That section belongs to another project",
        "uncompletable"=>"This task can't be completed",
        _=>return unavailable()
    };
    (StatusCode::BAD_REQUEST, Json(json!({"error":message}))).into_response()
}

/// The text of the due date that a completion has to have. A task that only has the day shows
/// that as its text, and a completion of it has none.
fn due_text(due: &Due, stored: &Value) -> Option<String> {
    let unwritten = stored.is_null() && due.string == due.date;
    (!unwritten).then(|| due.string.clone())
}

fn confirmed(body: &Value, action: &str, id: Option<Uuid>, created: bool) -> bool {
    if action == "delete" {
        return body == &json!({"deleted":true});
    }
    let Ok(task) = Task::deserialize(&body["task"]) else {
        return false;
    };
    if !valid_snapshot(&task)
        || id.is_some_and(|id| task.id != id)
        || created && (action != "create" || task.version != 1)
        || serde_json::to_value(&task).ok().as_ref() != Some(&body["task"])
    {
        return false;
    }
    if action != "close" {
        return body == &json!({"task":task});
    }
    if body.get("completion").is_none() || body.as_object().is_none_or(|o| o.len() != 2) {
        return false;
    }
    let c = &body["completion"];
    if c.is_null() {
        return task.checked;
    }
    let Some(cid) = c["id"].as_str().and_then(parse_uuid) else {
        return false;
    };
    if !task.checked {
        let Some(due) = task.due.as_ref().filter(|d| d.is_recurring) else {
            return false;
        };
        let prior = &c["due"];
        return day(&prior["date"])
            && (prior["time"].is_null() || time(&prior["time"]))
            && c["completedAt"]
                .as_str()
                .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok())
            && c == &json!({"id":cid,"taskId":task.id,"projectId":task.project_id,"content":body["task"]["content"],
            "completedAt":c["completedAt"],"due":{"date":prior["date"],"time":prior["time"],"string":due_text(due, &prior["string"])},
            "nextDue":{"date":due.date,"time":due.time},"closed":false,"source":"app","canUndo":true});
    }
    let due = task
        .due
        .map(|d| json!({"date":d.date,"time":d.time,"string":due_text(&d, &c["due"]["string"])}));
    c == &json!({"id":cid,"taskId":task.id,"projectId":task.project_id,"content":body["task"]["content"],
        "completedAt":body["task"]["completedAt"],"due":due,"nextDue":null,"closed":true,"source":"app","canUndo":true})
}

pub(super) async fn run(
    pool: PgPool,
    actor: VerifiedWrite,
    op: Op,
    id: Option<Uuid>,
    fields: &Fields,
    delete: bool,
) -> Result<Response, Response> {
    let action = match op {
        _ if delete => "delete",
        Op::Close => "close",
        Op::Reopen => "reopen",
        _ if id.is_some() => "edit",
        _ => "create",
    };
    let fail = |e| failed(e, "Failed to save task");
    let mut base = Utc::now().date_naive();
    if matches!(action, "edit" | "create")
        && !fields.contains_key("today")
        && let Some(due) = fields.get("due").filter(|v| v["date"].is_null())
        && let Some(zone) = due["timezone"].as_str().filter(|z| z.len() <= 128)
    {
        let name = zones::zone_name(&pool, zone).await.map_err(fail)?;
        let name = name.ok_or_else(|| invalid("due", "must be an IANA time zone"))?;
        base = zones::today(&pool, &name).await.map_err(fail)?;
    }
    let mut data = if delete {
        json!({})
    } else {
        normalized(action, fields, base)?
    };
    if !name_zone(&pool, &mut data).await.map_err(fail)? {
        return Err(invalid("due", "must be an IANA time zone"));
    }
    let mut tx = pool.begin().await.map_err(fail)?;
    let mut reply = Value::Null;
    for attempt in 0..2 {
        reply =
            sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_local_task($1,$2,$3,$4,$5)")
                .bind(&actor.user_id)
                .bind(actor.operation_id)
                .bind(action)
                .bind(id)
                .bind(&data)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await
                .map_err(
                    |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                        Some("K0007") => unavailable(),
                        Some("K0011") => refused("uncompletable"),
                        Some("22023") => invalid("task", "Invalid task data"),
                        _ => fail(e),
                    },
                )?;
        let Some(due) = reply.get("calculate") else {
            break;
        };
        if attempt != 0 || !matches!(action, "edit" | "close") {
            return Err(unavailable());
        }
        let today = fields
            .get("today")
            .unwrap_or(&due["today"])
            .as_str()
            .and_then(|s| web_date(s).ok())
            .map(repeat::local_day)
            .ok_or_else(unavailable)?;
        let now = if action == "close" {
            fields.get("now")
        } else {
            None
        }
        .unwrap_or(&due["now"])
        .as_str()
        .and_then(|s| s.get(..5))
        .and_then(|s| NaiveTime::parse_from_str(s, "%H:%M").ok())
        .ok_or_else(unavailable)?;
        data["baseVersion"] = due["version"].clone();
        data["next"] = repeat::advance(due, today, now).map_err(|error| {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error":error})),
            )
                .into_response()
        })?;
    }
    if let Some(code) = reply["code"].as_str() {
        if matches!(code, "task_limit" | "label_limit") {
            return Err(plan_limit(code, &reply));
        }
        return Err(refused(code));
    }
    let created = reply["created"].as_bool().ok_or_else(unavailable)?;
    let body = &reply["body"];
    if !confirmed(body, action, id, created) {
        return Err(unavailable());
    }
    tx.commit().await.map_err(fail)?;
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(body),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(v: Value) -> Result<Value, Response> {
        normalized("create", v.as_object().unwrap(), Utc::now().date_naive())
    }
    #[test]
    fn normalizes_wall_clock_names_and_removes_private_fields() {
        let data=parse(json!({"content":"new","id":"ignored","key":"ignored","checked":true,"labels":["A","a"," B"],
            "due":{"date":"2025-04-07","time":"13:05:30","timezone":"America/Toronto","isRecurring":true}})).unwrap();
        assert_eq!(
            data,
            json!({"content":"new","labels":["A","B"],"due":{"date":"2025-04-07","time":"13:05","timezone":"America/Toronto","lang":"en","string":"2025-04-07 13:05"}})
        );
    }
    #[test]
    fn rejects_invalid_fields_and_never_downgrades_repeat_rules() {
        for fields in [
            json!({"priority":5}),
            json!({"labels":["bad name"]}),
            json!({"duration":{"amount":0,"unit":"day"}}),
            json!({"due":{"date":"2024-01-01","timezone":"UTC"}}),
            json!({"deadline":{"date":"2026-02-29"}}),
        ] {
            let mut data = fields;
            data["content"] = json!("example");
            assert_eq!(parse(data).unwrap_err().status(), 400);
        }
        for rule in [
            "weekly",
            "every! week",
            "ev monday",
            "after 1 day",
            "Everyday",
        ] {
            let data = parse(json!({"content":"sample","due":{"date":"2026-02-01","string":rule}}))
                .unwrap();
            assert!(data["due"]["repeat"].is_object());
        }
        assert_eq!(
            parse(json!({"content":"test","due":{"string":"every turn"}}))
                .unwrap_err()
                .status(),
            400
        );
    }
}
