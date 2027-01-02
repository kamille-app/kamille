//! Keep request validation and receipt rendering in the phone contract. The
//! same locked operations as web perform the changes, even for offline writes.
use super::*;
use crate::{
    database::PREPARE,
    mobile_zone,
    public::{
        input,
        task_routes::{Op, actions, local},
    },
};
use axum::body::to_bytes;
use chrono::{DateTime, NaiveDateTime, TimeDelta, Utc};

/// The most tasks that one request can duplicate.
pub(super) const COPIES: usize = 25;

pub(super) fn kind(action: &str) -> Option<&'static str> {
    Some(match action {
        "tasks.addTask" => "create",
        "tasks.editTask" => "edit",
        "tasks.removeTask" => "delete",
        "tasks.completeTask" => "close",
        "tasks.reopenTask" => "reopen",
        "tasks.rescheduleTask" => "reschedule-one",
        "tasks.rescheduleOverdue" => "reschedule",
        "tasks.reorderDay" => "day",
        "tasks.reorderTasks" => "reorder",
        "tasks.duplicateTask" => "duplicate",
        "tasks.undoCompletion" => "undo",
        "tasks.bulkTasks" => "bulk",
        _ => return None,
    })
}

fn invalid(path: &str, message: &str) -> Response {
    input::invalid(true, path, message)
}
pub(super) fn uuid(v: &Value) -> Result<Uuid, Response> {
    v.as_str()
        .and_then(parse_uuid)
        .filter(|id| id.get_version_num() == 4)
        .ok_or_else(|| invalid("id", "must be a new UUID"))
}

pub(super) async fn validation(reply: Response) -> Response {
    let Some(body) = to_bytes(reply.into_body(), 4096)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    else {
        return unavailable();
    };
    if let Some((key, v)) = body["details"]["fieldErrors"]
        .as_object()
        .and_then(|o| o.iter().next())
    {
        return invalid(
            match key.as_str() {
                "content" => "title",
                "expectedVersion" => "version",
                "childOrder" => "order",
                "parentTaskId" => "parentId",
                s => s,
            },
            v[0].as_str().unwrap_or("Invalid field"),
        );
    }
    invalid("due", body["error"].as_str().unwrap_or("Invalid due date"))
}

async fn clock(
    pool: &PgPool,
    user: &str,
    query: &str,
    fields: &Fields,
    complete: bool,
) -> Result<(NaiveDateTime, Option<DateTime<Utc>>), Response> {
    let now = Utc::now();
    let at = if complete && let Some(v) = fields.get("completedAt") {
        let Some(t) = v
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|t| t.with_timezone(&Utc))
            .filter(|t| *t >= now - TimeDelta::days(30) && *t <= now + TimeDelta::minutes(5))
        else {
            return Err(invalid(
                "completedAt",
                "completedAt must be in the last 30 days",
            ));
        };
        Some(t.min(now))
    } else {
        None
    };
    let zone = url::form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| key == "timeZone")
        .map(|(_, v)| v);
    let (_, name) = mobile_zone(pool, user, zone.as_deref())
        .await
        .map_err(|e| Missed::from(e).app())?
        .ok_or_else(|| invalid("timeZone", "timeZone must be a name such as Europe/Oslo"))?;
    let local = sqlx::query_scalar("SELECT $1::timestamptz AT TIME ZONE $2")
        .bind(at.unwrap_or(now))
        .bind(name)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(|e| Missed::from(e).app())?;
    Ok((local, at))
}

async fn prepare(
    pool: &PgPool,
    writer: &PgPool,
    user: &User,
    kind: &str,
    fields: &Fields,
    today: chrono::NaiveDate,
) -> Result<Value, Response> {
    let mut data = Fields::new();
    if matches!(kind, "edit" | "close" | "reopen" | "reschedule-one") {
        let version = fields
            .get("version")
            .and_then(Value::as_i64)
            .filter(|n| *n >= 1)
            .ok_or_else(|| invalid("version", "must be a positive integer"))?;
        data.insert("expectedVersion".into(), json!(version));
    }
    if kind == "duplicate" {
        return Ok(json!({"copyId":uuid(fields.get("id").unwrap_or(&Value::Null))?}));
    }
    if kind == "reschedule-one" {
        let date = fields
            .get("date")
            .filter(|v| v.is_null() || v.as_str().is_some_and(|s| crate::web_date(s).is_ok()))
            .ok_or_else(|| invalid("date", "needs a date or null"))?;
        data.insert("date".into(), date.clone());
        return Ok(Value::Object(data));
    }
    if kind == "close" {
        for (key, to) in [
            ("endRecurrence", "forever"),
            ("resetSubtasks", "resetSubtasks"),
        ] {
            if let Some(value) = fields.get(key) {
                data.insert(to.into(), value.clone());
            }
        }
    }
    if matches!(kind, "bulk" | "reorder" | "day" | "reschedule") {
        let limit = match kind {
            "bulk" if fields.get("action") == Some(&json!("duplicate")) => COPIES,
            "bulk" => 100,
            "reorder" => 1000,
            _ => 500,
        };
        let ids = fields
            .get("taskIds")
            .and_then(|v| target_ids(v, limit))
            .ok_or_else(|| invalid("taskIds", "Invalid task selection"))?;
        data.insert("taskIds".into(), ids);
        if kind == "bulk" {
            for key in [
                "action",
                "projectId",
                "sectionId",
                "priority",
                "addLabels",
                "removeLabels",
            ] {
                if let Some(value) = fields.get(key) {
                    let mut value = value.clone();
                    if key == "priority" {
                        value = priority(&value)
                            .ok_or_else(|| invalid("priority", "must be 1 to 4"))?;
                    }
                    if let Some(list) = value.as_array_mut() {
                        for item in list {
                            if let Some(s) = item.as_str() {
                                *item = json!(js_trim(s));
                            }
                        }
                    }
                    data.insert(key.into(), value);
                }
            }
        }
        if matches!(kind, "bulk" | "reschedule")
            && let Some(date) = fields.get("date")
        {
            data.insert("date".into(), date.clone());
        }
        data.insert("today".into(), json!(today));
        if let Err(e) = task_routes::batch(
            match kind {
                "bulk" => Op::Bulk,
                "reschedule" => Op::Reschedule,
                _ => Op::Reorder,
            },
            &data,
        ) {
            return Err(validation(e).await);
        }
        return Ok(Value::Object(data));
    }
    if matches!(kind, "create" | "edit") {
        let mut sent = fields.clone();
        if kind == "create" {
            if sent.contains_key("title") == sent.contains_key("quickAdd") {
                return Err(invalid("title", "send either title or quickAdd"));
            }
            if let Some(v) = sent.remove("quickAdd") {
                let text = v
                    .as_str()
                    .map(js_trim)
                    .filter(|s| (1..=500).contains(&s.encode_utf16().count()))
                    .ok_or_else(|| invalid("quickAdd", "must be 1 to 500 characters"))?;
                let parsed = quick::resolve(
                    pool,
                    user,
                    Writer(Some(writer.clone())),
                    text,
                    today,
                    &HashSet::new(),
                )
                .await?;
                if parsed["title"] == "" {
                    return Err(invalid("quickAdd", "Nothing is left for the title"));
                }
                for k in ["title", "priority", "labels", "projectId", "due"] {
                    if !parsed[k].is_null()
                        && !(k == "projectId" && sent.get("parentId").is_some_and(|v| !v.is_null()))
                    {
                        sent.entry(k).or_insert(parsed[k].clone());
                    }
                }
            }
        }
        for (key, to) in [
            ("projectId", "projectId"),
            ("sectionId", "sectionId"),
            ("parentId", "parentTaskId"),
            ("order", "childOrder"),
            ("title", "content"),
            ("description", "description"),
            ("duration", "duration"),
            ("deadline", "deadline"),
            ("priority", "priority"),
            ("labels", "labels"),
            ("due", "due"),
        ] {
            let Some(mut value) = sent.remove(key) else {
                continue;
            };
            match key {
                "title" | "description" => {
                    value = json!(js_trim(
                        value.as_str().ok_or_else(|| invalid(key, "must be text"))?
                    ))
                }
                "priority" => {
                    value = priority(&value).ok_or_else(|| invalid(key, "must be 1 to 4"))?
                }
                "deadline" if !value.is_null() => value = json!({"date":value}),
                "due" if !value.is_null() => {
                    let o = value
                        .as_object()
                        .ok_or_else(|| invalid(key, "must be a date"))?;
                    let mut due = json!({});
                    if !value["date"].is_null() {
                        due["date"] = value["date"].clone();
                    }
                    if let Some(time) = o.get("time") {
                        due["time"] = time.clone();
                    }
                    if !value["timeZone"].is_null() {
                        due["timezone"] = value["timeZone"].clone();
                    }
                    if !value["recurrence"].is_null() {
                        let rule = js_trim(value["recurrence"].as_str().unwrap_or_default());
                        if !local::repeating(rule) {
                            return Err(invalid("due.recurrence", "Invalid repeat rule"));
                        }
                        due["string"] = json!(rule);
                    }
                    value = due;
                }
                _ => {}
            }
            data.insert(to.into(), value);
        }
        if kind == "edit" && data.len() == 1 {
            return Err(invalid("", "send at least one field to change"));
        }
    }
    let mut command = match local::normalized(kind, &data, today) {
        Ok(v) => v,
        Err(e) => return Err(validation(e).await),
    };
    let named = local::name_zone(pool, &mut command).await;
    if !named.map_err(|e| Missed::from(e).app())? {
        return Err(invalid("due", "must be an IANA time zone"));
    }
    if kind == "create" {
        command["newId"] = json!(uuid(fields.get("id").unwrap_or(&Value::Null))?);
    }
    Ok(command)
}

async fn rejection(reason: &Value, action: &str) -> Response {
    match reason["code"].as_str().unwrap_or_default() {
        "latest" => return answer::error(action, &json!({"code":"not_latest"})),
        "idempotency_key_reused"
        | "id_taken"
        | "already_open"
        | "date_changed"
        | "not_found"
        | "completion_not_found"
        | "project_not_found"
        | "section_not_found" => return answer::error(action, reason),
        _ => {}
    }
    let err = actions::error(reason);
    let status = err.status();
    let bytes = to_bytes(err.into_body(), 4096).await.unwrap_or_default();
    let body = serde_json::from_slice::<Value>(&bytes).unwrap_or_default();
    let msg = match reason["code"].as_str() {
        Some("completed") => "This task is completed",
        Some("different_day") => "Only tasks due on the same day can be reordered",
        _ if status.is_client_error() => body["error"].as_str().unwrap_or("Invalid task"),
        _ => return unavailable(),
    };
    let (status, code) = if status == StatusCode::FORBIDDEN {
        (status, "todoist_plan_limit")
    } else {
        (StatusCode::CONFLICT, "not_allowed")
    };
    (
        status,
        Json(json!({"error":{"code":code,"message":format!("{}.",msg.trim_end_matches('.'))}})),
    )
        .into_response()
}

/// The answer to an earlier request with this key, if there was one. The
/// database looks for it before anything else. This asks for a change of a task
/// that can't exist, with the same status, so it never saves something new.
pub(super) async fn stored<const BODY: bool>(
    pool: &PgPool,
    writer: &PgPool,
    user: &User,
    action: &str,
    input: &AppInput<true, BODY>,
) -> Result<Option<Response>, Response> {
    let (key, hash) = input.receipt.as_ref().ok_or_else(unavailable)?;
    let kind = match action {
        "tasks.addTask" | "tasks.duplicateTask" | "tasks.addProject" | "tasks.addSection" => {
            "duplicate"
        }
        _ => "reschedule-one",
    };
    let reply = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_phone_task($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(key)
    .bind(hash)
    .bind(kind)
    .bind(Uuid::nil())
    .bind(json!({"copyId":Uuid::nil()}))
    .persistent(*PREPARE)
    .fetch_one(writer)
    .await
    .map_err(|e| Missed::from(e).app())?;
    if reply["code"] == "idempotency_key_reused" {
        return Err(answer::error(action, &reply));
    }
    if reply["replayed"] != true {
        return Ok(None);
    }
    let reply = Json(reply).into_response();
    Ok(Some(
        answer::present(pool, writer, user, action, reply).await,
    ))
}

pub(super) async fn write<const BODY: bool>(
    pool: &PgPool,
    writer: &PgPool,
    user: &User,
    action: &str,
    kind: &str,
    id: Option<&str>,
    input: &AppInput<true, BODY>,
) -> Result<Response, Response> {
    let (key, hash) = input.receipt.as_ref().ok_or_else(unavailable)?;
    let target = id
        .map(|id| parse_uuid(id).ok_or_else(|| crate::not_found("Task not found.")))
        .transpose()?;
    let complete =
        kind == "close" || kind == "bulk" && input.fields.get("action") == Some(&json!("complete"));
    let (local_time, at) = if matches!(kind, "create" | "edit" | "close" | "bulk" | "reschedule") {
        clock(pool, &user.id, &input.query, &input.fields, complete).await?
    } else {
        (Utc::now().naive_utc(), None)
    };
    let mut data = prepare(pool, writer, user, kind, &input.fields, local_time.date()).await?;
    if let Some(at) = at {
        data["completedAt"] = json!(at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
    }
    if kind == "bulk" {
        data["now"] = json!(local_time.format("%H:%M").to_string());
    }
    let fail = |e| Missed::from(e).app();
    let code = |e: &sqlx::Error| e.as_database_error()?.code().map(|code| code.into_owned());
    let mut tx = writer.begin().await.map_err(fail)?;
    let mut reply = Value::Null;
    for _ in 0..2 {
        let result = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_phone_task($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(key)
        .bind(hash)
        .bind(kind)
        .bind(target)
        .bind(&data)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await;
        reply = match result {
            Ok(reply) => reply,
            Err(e) if code(&e).as_deref() == Some("K0011") => {
                return Err(rejection(&json!({"code":"uncompletable"}), action).await);
            }
            Err(e) => return Err(fail(e)),
        };
        let Some(due) = reply.get("calculate") else {
            break;
        };
        if kind == "close" {
            data["baseVersion"] = due["version"].clone();
            data["next"] = quick::repeat::advance(due, local_time.date(), local_time.time())
                .map_err(|message| invalid("due.recurrence", &message))?;
        } else {
            data["rules"] = actions::calculate(due, &data)?;
        }
    }
    if let Some(code) = reply["code"].as_str() {
        tx.rollback().await.map_err(fail)?;
        if code == "version_conflict" {
            let current = answer::load(
                pool,
                writer,
                user,
                "tasks.editTask",
                &json!({"taskId":target}),
            )
            .await?;
            return Err(answer::error(
                action,
                &json!({"code":code,"current":current}),
            ));
        }
        return Err(rejection(&reply, action).await);
    }
    if !reply["replayed"].is_boolean() || reply.get("result").is_none() {
        return Err(unavailable());
    }
    tx.commit().await.map_err(fail)?;
    Ok(answer::present(pool, writer, user, action, Json(reply).into_response()).await)
}
