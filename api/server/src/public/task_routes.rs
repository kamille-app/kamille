//! Web task transport. Bind targets to the URL and actor to the session.
//! Private commands and receipts are never supplied by or returned to clients.
pub(super) mod actions;
pub(super) mod allowance;
pub(super) mod comments;
pub(crate) mod history;
pub(super) mod karma;
pub(super) mod local;
pub(super) mod structure;
use super::{
    Contract, Writer,
    input::Input,
    lane::{self, Missed},
};
use crate::{
    ApiError, User, completions, filter_reads, js_trim, parse_uuid, productivity, task_activity,
    web_date, write_auth::VerifiedWrite,
};
use allowance::{Growth, Table};
use axum::{
    Extension, Json, Router,
    body::{Body, Bytes, to_bytes},
    extract::{FromRequest, Path, Query, Request, State},
    http::{Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::{get, patch, post, put},
};
use chrono::{DateTime, SecondsFormat};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Task,
    Project,
    Section,
    Label,
    Filter,
    View,
    Close,
    Reopen,
    Duplicate,
    Undo,
    Reorder,
    Reschedule,
    Bulk,
    Comment,
    Karma,
}

pub(super) fn routes() -> Router<PgPool> {
    use Op::*;
    let mut router = Router::new()
        .route("/api/tasks/changes", get(changes))
        .route("/api/tasks/karma", get(karma::get))
        .route("/api/tasks/{id}/comments", get(comments::get))
        .route("/api/tasks/history", get(history::get))
        .route("/api/tasks/completions", get(completed))
        .route("/api/tasks/filters/{id}/tasks", get(filtered));
    for (path, op) in [
        ("/api/tasks", Task),
        ("/api/tasks/projects", Project),
        ("/api/tasks/sections", Section),
        ("/api/tasks/labels", Label),
        ("/api/tasks/filters", Filter),
    ] {
        router = router.route(path, post(write).layer(Extension(op))).route(
            &format!("{path}/{{id}}"),
            patch(write).delete(write).layer(Extension(op)),
        );
    }
    for (path, op) in [
        ("/api/tasks/{id}/close", Close),
        ("/api/tasks/{id}/reopen", Reopen),
        ("/api/tasks/{id}/duplicate", Duplicate),
        ("/api/tasks/completions/{id}/undo", Undo),
        ("/api/tasks/reorder", Reorder),
        ("/api/tasks/reschedule", Reschedule),
        ("/api/tasks/bulk", Bulk),
        ("/api/tasks/{id}/comments", Comment),
    ] {
        router = router.route(path, post(write).layer(Extension(op)));
    }
    router
        .route("/api/tasks/view-options", put(write).layer(Extension(View)))
        .route(
            "/api/tasks/{id}/comments/{commentId}",
            patch(write).delete(write).layer(Extension(Comment)),
        )
        .route("/api/tasks/karma", patch(write).layer(Extension(Karma)))
}

fn invalid(field: &str, message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":"Invalid request payload",
        "details":{"formErrors":[],"fieldErrors":{(field):[message]}}})),
    )
        .into_response()
}

fn unavailable() -> Response {
    Contract::Web.error(StatusCode::SERVICE_UNAVAILABLE)
}

type Params = Vec<(String, String)>;

fn instant(input: &str) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(input)
        .map(|n| n.to_utc())
        .ok()
        .or_else(|| DateTime::parse_from_rfc2822(input).ok().map(|v| v.to_utc()))
        .or_else(|| {
            web_date(input)
                .ok()?
                .and_hms_opt(0, 0, 0)
                .map(|v| v.and_utc())
        })
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(input, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|v| v.and_utc())
        })?;
    (at.timestamp_subsec_millis() < 1000).then(|| at.to_rfc3339_opts(SecondsFormat::Millis, true))
}

// Only the first occurrence counts, including a first empty value.
fn query(params: &mut Params, history: bool) -> Option<Response> {
    let mut seen = HashSet::new();
    for (key, raw) in params {
        if !seen.insert(key.as_str()) || raw.is_empty() {
            continue;
        }
        let message = match key.as_str() {
            "taskId" if history => continue,
            "projectId" | "taskId" if parse_uuid(raw).is_none() => "must be a UUID",
            "since" | "until" => {
                if let Some(at) = instant(raw) {
                    *raw = at;
                    continue;
                } else {
                    "must be an ISO date and time"
                }
            }
            "limit" if !history && (raw.len() > 3 || !raw.bytes().all(|n| n.is_ascii_digit())) => {
                "must be one to three digits"
            }
            "cursor" if history && raw.encode_utf16().count() > 2000 => {
                "must be at most 2000 characters"
            }
            "events"
                if history
                    && (raw.len() > 400
                        || raw.split(',').any(|e| !task_activity::EVENTS.contains(&e))) =>
            {
                "must be History filters"
            }
            _ => continue,
        };
        return Some(invalid(key, message));
    }
    None
}
pub(super) async fn changes(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
) -> Result<Json<Value>, ApiError> {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Mutex},
        time::Instant,
    };
    static OPEN: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);
    let (revision, linked) = sqlx::query_as::<_, (i32, bool)>(
        "SELECT coalesce((SELECT revision FROM public.task_changes WHERE user_id=$1),0),
            EXISTS (SELECT FROM public.kamille_api_todoist WHERE user_id=$1)",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to read task changes"))?;
    // The poll remains a read even if the asynchronous sync attempt fails.
    // Match the 30-second process gate in page-open-sync.ts.
    if linked
        && let Some(writer) = writer
        && let Ok(mut asked) = OPEN.lock()
        && asked
            .get(&user.id)
            .is_none_or(|at| at.elapsed().as_secs() >= 30)
    {
        if asked.len() >= 2048 {
            asked.retain(|_, at| at.elapsed().as_secs() < 30);
            if asked.len() >= 2048
                && let Some(key) = asked
                    .iter()
                    .min_by_key(|(_, v)| **v)
                    .map(|(k, _)| k.clone())
            {
                asked.remove(&key);
            }
        }
        asked.insert(user.id.clone(), Instant::now());
        tokio::spawn(async move {
            if sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_enqueue($1,$2,'todoist-open')",
            )
            .bind(user.id)
            .bind(Uuid::new_v4())
            .persistent(*crate::database::PREPARE)
            .fetch_one(&writer)
            .await
            .is_err()
            {
                tracing::warn!("Todoist page-open sync could not be queued");
            }
        });
    }
    Ok(Json(json!({"revision":revision})))
}
async fn completed(
    pool: State<PgPool>,
    user: Extension<User>,
    Query(mut params): Query<Params>,
) -> Result<Response, ApiError> {
    if let Some(error) = query(&mut params, false) {
        return Ok(error);
    }
    Ok(completions::web(pool, user, Query(params))
        .await?
        .into_response())
}
type Fields = Map<String, Value>;

async fn input(req: Request, op: Op) -> Result<Fields, Response> {
    if *req.method() == Method::DELETE || op == Op::Undo {
        return Ok(Fields::new());
    }
    let req = if matches!(op, Op::Close | Op::Reopen | Op::Duplicate) {
        let (mut parts, body) = req.into_parts();
        let bytes = to_bytes(body, 1_048_576)
            .await
            .map_err(|_| Contract::Web.error(StatusCode::PAYLOAD_TOO_LARGE))?;
        if bytes.is_empty() {
            return Ok(Fields::new());
        }
        // These routes historically allow optional JSON sent without a type.
        if !parts.headers.contains_key(header::CONTENT_TYPE) {
            parts.headers.insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("application/json"),
            );
        }
        Request::from_parts(parts, Body::from(bytes))
    } else {
        req
    };
    let mut fields = Input::<false>::from_request(req, &()).await?.fields;
    for (k, v) in &mut fields {
        if let Value::String(text) = v
            && matches!(
                k.as_str(),
                "name" | "description" | "clientRequestId" | "content" | "query" | "label"
            )
        {
            *text = js_trim(text).to_owned();
        }
        if let Some(n) = v.as_f64()
            && n.fract() == 0.0
            && n.abs() <= 9_007_199_254_740_991.0
        {
            *v = json!(n as i64)
        }
    }
    Ok(fields)
}

fn missing(op: Op) -> Response {
    let msg = match op {
        Op::Project => "Project not found",
        Op::Section => "Section not found",
        Op::Label => "Label not found",
        Op::Filter => "Filter not found",
        Op::Undo => "Completion not found",
        Op::Comment => "Comment not found",
        _ => "Task not found",
    };
    ApiError::not_found(msg).into_response()
}
fn text(v: &Value, min: usize, max: usize) -> bool {
    v.as_str()
        .is_some_and(|s| (min..=max).contains(&s.encode_utf16().count()))
}
fn time(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        let p: Vec<_> = s.split(':').collect();
        matches!(p.len(), 2 | 3)
            && p.iter().enumerate().all(|(i, n)| {
                n.len() == 2
                    && n.bytes().all(|c| c.is_ascii_digit())
                    && n.parse::<u8>()
                        .is_ok_and(|v| v < if i == 0 { 24 } else { 60 })
            })
    })
}
fn encoded(v: Value) -> Bytes {
    Bytes::from(v.to_string())
}

fn selected(fields: &Fields, keys: &[&str]) -> Fields {
    keys.iter()
        .filter_map(|&key| Some((key.to_owned(), fields.get(key)?.clone())))
        .collect()
}

/// The same number as in web/src/components/tasks/BulkActionBar.tsx.
const COPIES: usize = 100;

pub(super) fn batch(op: Op, f: &Fields) -> Result<Value, Response> {
    let err = || invalid("taskIds", "must be a list of task ids");
    let ids = f.get("taskIds").and_then(Value::as_array).ok_or_else(err)?;
    let limit = if op == Op::Reorder { 1000 } else { 500 };
    if op == Op::Bulk && f.get("action") == Some(&json!("duplicate")) && ids.len() > COPIES {
        let message = format!("You can duplicate at most {COPIES} tasks at once.");
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error":message}))).into_response());
    }
    if !(1..=limit).contains(&ids.len()) {
        return Err(err());
    }
    let mut seen = HashSet::new();
    let mut tasks = Vec::new();
    for id in ids {
        let raw = id.as_str().ok_or_else(err)?;
        let id = parse_uuid(raw).ok_or_else(err)?;
        if seen.insert(id) {
            tasks.push(id);
        }
    }
    if op == Op::Reorder {
        return Ok(json!({"taskIds":tasks}));
    }
    let date = |v: &Value| v.as_str().is_some_and(|d| web_date(d).is_ok());
    if f.get("date").is_some_and(|v| !v.is_null() && !date(v))
        || f.get("today").is_some_and(|v| !date(v))
    {
        return Err(invalid("date", "must be a YYYY-MM-DD date"));
    }
    if op == Op::Reschedule {
        if !f.contains_key("today") || !f.contains_key("date") {
            return Err(invalid("date", "needs a date or null"));
        }
        return Ok(json!({"taskIds":tasks,"date":f["date"],"today":f["today"]}));
    }
    if f.get("priority")
        .is_some_and(|p| !matches!(p.as_u64(), Some(1..=4)))
    {
        return Err(invalid("priority", "must be 1, 2, 3 or 4"));
    }
    for k in ["projectId", "sectionId"] {
        if let Some(v) = f.get(k) {
            if k == "sectionId" && v.is_null() {
                continue;
            }
            if v.as_str().and_then(parse_uuid).is_none() {
                return Err(invalid(k, "must be a UUID"));
            }
        }
    }
    if f.get("now").is_some_and(|v| !time(v)) {
        return Err(invalid("now", "must be a time"));
    }
    if f.get("clientRequestId").is_some_and(|v| !text(v, 1, 64)) {
        return Err(invalid("clientRequestId", "must be 1 to 64 characters"));
    }
    for key in ["addLabels", "removeLabels"] {
        if let Some(v) = f.get(key)
            && !v.as_array().is_some_and(|labels| {
                labels.len() <= 30
                    && labels.iter().all(|l| {
                        l.as_str().is_some_and(|s| {
                            let name = js_trim(s);
                            (1..=60).contains(&name.encode_utf16().count())
                                && !name.contains(|c: char| {
                                    matches!(c, '@' | '\u{feff}')
                                        || (c.is_whitespace() && c != '\u{85}')
                                })
                        })
                    })
            })
        {
            return Err(invalid(key, "must be a list of labels"));
        }
    }
    let action = f.get("action").and_then(Value::as_str).unwrap_or_default();
    let target = match action {
        "date" | "deadline" => f
            .get("date")
            .cloned()
            .ok_or_else(|| invalid("date", "needs a date or null"))?,
        "priority" => f
            .get("priority")
            .cloned()
            .ok_or_else(|| invalid("priority", "needs a priority"))?,
        "move" => json!([
            f.get("projectId")
                .ok_or_else(|| invalid("projectId", "needs a project"))?,
            f.get("sectionId")
        ]),
        "complete" | "delete" => Value::Null,
        "labels"
            if ["addLabels", "removeLabels"].iter().all(|k| {
                f.get(*k)
                    .and_then(Value::as_array)
                    .is_none_or(Vec::is_empty)
            }) =>
        {
            return Err(invalid("addLabels", "needs a label to add or remove"));
        }
        "labels" | "duplicate" => Value::Null,
        _ => return Err(invalid("action", "must be a task action")),
    };
    Ok(json!({"action":action,"taskIds":tasks,"target":target}))
}

async fn write(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Extension(op): Extension<Op>,
    req: Request,
) -> Result<Response, Response> {
    use Op::*;
    let uri = req.uri().clone();
    let method = req.method().clone();
    let post = method == Method::POST;
    let delete = method == Method::DELETE;
    let path = uri
        .path()
        .trim_start_matches("/api/tasks/")
        .split('/')
        .collect::<Vec<_>>();
    let raw = match op {
        Close | Reopen | Duplicate | Comment => path.first(),
        Undo => path.get(1),
        Task | Project | Section | Filter | Label if !post => path.last(),
        _ => None,
    };
    let id = raw
        .map(|s| parse_uuid(s).ok_or_else(|| missing(if op == Comment { Task } else { op })))
        .transpose()?;
    if op == Comment && !post && path.last().and_then(|s| parse_uuid(s)).is_none() {
        return Err(missing(Comment));
    }
    let fields = input(req, op).await?;
    let pool = State(writer.0.ok_or_else(unavailable)?);
    let db = pool.0.clone();
    let comment_id = if op == Comment && !post {
        path.last().and_then(|s| parse_uuid(s))
    } else {
        None
    };

    // Comments and goals wait for Todoist, and would hold up other changes. The
    // steps of a comment in the database line up by themselves. Goals lock no
    // tasks.
    if !matches!(op, Comment | Karma) {
        if op == Bulk && fields.get("action") == Some(&json!("duplicate")) {
            batch(op, &fields)?;
            if let Some(wait) = lane::copies(&user.id) {
                return Err(Contract::Web.limited(wait));
            }
        }
        let owner = user.id.clone();
        let work = async move { change(&reader, &db, &user.id, op, id, fields, delete).await };
        return lane::run(&owner, work)
            .await
            .unwrap_or_else(|why| Err(missed(why)));
    }
    let verified = Extension(VerifiedWrite {
        user_id: user.id.clone(),
        operation_id: Uuid::new_v4(),
    });
    let reply = match op {
        Comment => {
            let content = fields.get("content").and_then(Value::as_str).unwrap_or("");
            if !delete && !(1..=15000).contains(&content.encode_utf16().count()) {
                return Err(invalid("content", "must be 1 to 15000 characters"));
            }
            let key = if post {
                fields
                    .get("clientRequestId")
                    .map(|v| {
                        v.as_str()
                            .and_then(parse_uuid)
                            .ok_or_else(|| invalid("clientRequestId", "must be a UUID"))
                    })
                    .transpose()?
            } else {
                None
            };
            return comments::Thread {
                db: &db,
                user: &user.id,
                task: id.ok_or_else(|| missing(Task))?,
                comment: comment_id,
                receipt: None,
            }
            .write(
                if post {
                    "add"
                } else if delete {
                    "delete"
                } else {
                    "edit"
                },
                content,
                key,
            )
            .await;
        }
        _ => {
            let command = Value::Object(selected(
                &fields,
                &[
                    "dailyGoal",
                    "weeklyGoal",
                    "daysOff",
                    "vacationMode",
                    "karmaDisabled",
                ],
            ));
            crate::task_comments::write(pool, verified, encoded(command)).await
        }
    };
    if reply.status() == StatusCode::OK && op == Karma {
        let bytes = to_bytes(reply.into_body(), 4096)
            .await
            .map_err(|_| unavailable())?;
        let admission: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        let account = admission["accountId"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(unavailable)?;
        return karma::update(&reader, &db, &user.id, account, admission["args"].clone()).await;
    }
    Ok(if reply.status() == StatusCode::NO_CONTENT {
        unavailable()
    } else {
        reply
    })
}

fn missed(why: Missed) -> Response {
    if why == Missed::Failed {
        return Contract::Web.error(StatusCode::INTERNAL_SERVER_ERROR);
    }
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, lane::WAIT)],
        Json(json!({"error":"Your last change is still being saved. Try again in a moment."})),
    )
        .into_response()
}

/// The answer to a change that the database ended.
fn failed(error: sqlx::Error, message: &'static str) -> Response {
    match error.into() {
        Missed::Busy => missed(Missed::Busy),
        Missed::Failed => ApiError::Web(StatusCode::INTERNAL_SERVER_ERROR, message).into_response(),
    }
}

/// What a change of tasks would add, if it can add anything.
fn growth(op: Op, id: Option<Uuid>, fields: &Fields) -> Option<Growth> {
    let text = |key| fields.get(key).and_then(Value::as_str);
    let size = |key| text(key).map_or(0, str::len);
    let receipt = text("clientRequestId").map(str::to_owned);
    match (op, id) {
        (Op::Task, None) => Some(Growth::Create {
            text: size("content") + size("description"),
            receipt,
        }),
        // Without a description, such as when deleting, nothing can get longer.
        (Op::Task | Op::Project | Op::Section, id) if size("description") > 0 => {
            Some(Growth::Describe {
                table: match op {
                    Op::Project => Table::Projects,
                    Op::Section => Table::Sections,
                    _ => Table::Tasks,
                },
                id,
                text: size("description"),
            })
        }
        (Op::Duplicate, Some(task)) => Some(Growth::Duplicate {
            tasks: vec![task],
            receipts: receipt.into_iter().collect(),
        }),
        (Op::Bulk, _) => Growth::bulk(fields),
        _ => None,
    }
}

async fn change(
    reader: &PgPool,
    db: &PgPool,
    user: &str,
    op: Op,
    id: Option<Uuid>,
    mut fields: Fields,
    delete: bool,
) -> Result<Response, Response> {
    use Op::*;
    if let Some(growth) = growth(op, id, &fields)
        && !allowance::fits(reader, user, growth)
            .await
            .map_err(|e| failed(e, "Failed to save task"))?
    {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({"error":allowance::NO_ROOM})),
        )
            .into_response());
    }
    let verified = VerifiedWrite {
        user_id: user.to_owned(),
        operation_id: Uuid::new_v4(),
    };
    match op {
        Project | Section | Label | Filter | View => {
            structure::run(db.clone(), verified, op, id, &fields, delete).await
        }
        Task | Close | Reopen => local::run(db.clone(), verified, op, id, &fields, delete).await,
        Duplicate => {
            if fields
                .get("clientRequestId")
                .is_some_and(|key| !text(key, 1, 128))
            {
                return Err(invalid("clientRequestId", "must be 1 to 128 characters"));
            }
            actions::run(
                db,
                user,
                "duplicate",
                id,
                Value::Object(selected(&fields, &["clientRequestId"])),
            )
            .await
        }
        Undo => actions::run(db, user, "undo", id, json!({})).await,
        Reorder | Reschedule | Bulk => {
            let command = batch(op, &fields)?;
            let (name, data) = match op {
                Reorder => ("reorder", command),
                Reschedule => ("reschedule", command),
                _ => {
                    fields.insert("taskIds".into(), command["taskIds"].clone());
                    for k in ["addLabels", "removeLabels"] {
                        if let Some(Value::Array(values)) = fields.get_mut(k) {
                            for v in values {
                                *v = json!(js_trim(v.as_str().unwrap_or_default()));
                            }
                        }
                    }
                    (
                        "bulk",
                        Value::Object(selected(
                            &fields,
                            &[
                                "taskIds",
                                "action",
                                "date",
                                "projectId",
                                "sectionId",
                                "addLabels",
                                "removeLabels",
                                "priority",
                                "today",
                                "now",
                                "clientRequestId",
                            ],
                        )),
                    )
                }
            };
            actions::run(db, user, name, None, data).await
        }
        Comment | Karma => Err(unavailable()),
    }
}

async fn filtered(
    pool: State<PgPool>,
    user: Extension<User>,
    path: Path<String>,
    params: Query<Params>,
) -> Result<Response, Response> {
    crate::pagination::param(&params, "today")
        .filter(|day| web_date(day).is_ok())
        .ok_or_else(|| invalid("today", "must be a YYYY-MM-DD date"))?;
    filter_reads::web(pool, user, path, params)
        .await
        .map_err(IntoResponse::into_response)
}
