//! Run the existing task endpoints in-process. Only fixed methods and paths
//! with checked UUIDs and encoded query values are available to tools.
use super::*;
use crate::{User, public::contract};
use axum::body::Body;
use chrono::NaiveDate;
use kamille_platform::zones;
use tower::ServiceExt;
type Result<T> = std::result::Result<T, Value>;

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "list_task_projects"
            | "list_tasks"
            | "search_tasks"
            | "get_task"
            | "add_task"
            | "update_task"
            | "complete_task"
            | "reopen_task"
    )
}
struct Tasks {
    api: Router,
    today: NaiveDate,
    now: String,
    saved: bool,
    projects: Value,
    sections: Value,
}
fn failed() -> Value {
    refused("Could not load tasks.")
}
fn invalid() -> Value {
    refused("Check the task fields and try again.")
}
fn fields(v: &Value, keys: &[&str]) -> Value {
    let mut out = json!({});
    for k in keys {
        out[*k] = v[*k].clone();
    }
    out
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn clip(v: &Value, max: usize) -> String {
    text(v).chars().take(max).collect()
}
fn id(v: &Value) -> Result<uuid::Uuid> {
    crate::parse_uuid(text(v)).ok_or_else(invalid)
}
impl Tasks {
    async fn request(&self, method: Method, path: &str, body: Value) -> Result<(u16, Value)> {
        let reads = method == Method::GET;
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/tasks{path}"))
            .header("content-type", "application/json")
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .map_err(|_| failed())?;
        let res = self.api.clone().oneshot(req).await.unwrap();
        let status = res.status();
        // The routes of the website leave a busy read to the layer that is not here.
        let waited = contract::busy(&res).is_some();
        let bytes = to_bytes(res.into_body(), 12 * 1024 * 1024)
            .await
            .map_err(|_| failed())?;
        // The account or its Todoist plan has no room, and the message says which.
        if status == 403
            && let Ok(body) = serde_json::from_slice::<Value>(&bytes)
            && let Some(message) = body["error"].as_str()
        {
            return Err(refused(message));
        }
        // Todoist or an earlier step can have the change already.
        if waited || status == 503 {
            let repeat = if reads {
                Repeat::Safe
            } else {
                Repeat::CheckFirst
            };
            return Err(repeat.tool());
        }
        if !status.is_success() {
            return Err(refused(match status.as_u16() {
                404 => "Task or project not found.",
                409 => "This task has changed. Reload it and check the current version.",
                400 | 422 => "Check the task fields, dates and repeat rule.",
                429 => "Too many requests at once. Try again in a moment.",
                _ => "Could not process this task.",
            }));
        }
        Ok((
            status.as_u16(),
            serde_json::from_slice(&bytes).map_err(|_| failed())?,
        ))
    }
    async fn get(&self, path: &str) -> Result<Value> {
        Ok(self.request(Method::GET, path, Value::Null).await?.1)
    }
    fn present(&self, t: &Value) -> Value {
        let mut out = fields(
            t,
            &[
                "id",
                "content",
                "parentTaskId",
                "labels",
                "duration",
                "checked",
                "completedAt",
                "subtasks",
                "commentCount",
                "version",
            ],
        );
        out["description"] = json!(clip(&t["description"], 2000));
        out["project"] = rows(&self.projects)
            .iter()
            .find(|p| p["id"] == t["projectId"])
            .map(|p| fields(p, &["id", "name", "isInbox"]))
            .unwrap_or_else(|| json!({"id":t["projectId"],"name":null,"isInbox":false}));
        out["section"] = rows(&self.sections)
            .iter()
            .find(|s| s["id"] == t["sectionId"])
            .map(|s| fields(s, &["id", "name"]))
            .unwrap_or_default();
        out["priority"] = json!(format!("p{}", 5 - t["priority"].as_i64().unwrap_or(1)));
        out["due"] = if t["due"].is_object() {
            let mut due = fields(&t["due"], &["date", "time", "isRecurring"]);
            due["repeat"] = if due["isRecurring"] == true {
                t["due"]["string"].clone()
            } else {
                Value::Null
            };
            due
        } else {
            Value::Null
        };
        out["overdue"] = json!(
            t["checked"] == false
                && t["due"]["date"]
                    .as_str()
                    .is_some_and(|day| day < self.today.to_string().as_str())
        );
        out["deadline"] = t["deadline"]["date"].clone();
        out
    }
    async fn places(&self, args: &Value) -> Result<Value> {
        let projects: Vec<_> = rows(&self.projects)
            .iter()
            .filter(|p| args["includeArchived"] == true || p["isArchived"] != true)
            .map(|p| {
                let mut project = fields(
                    p,
                    &[
                        "id",
                        "name",
                        "parentProjectId",
                        "isInbox",
                        "isFavorite",
                        "isArchived",
                        "openTaskCount",
                    ],
                );
                project["sections"] = Value::Array(
                    rows(&self.sections)
                        .iter()
                        .filter(|s| s["projectId"] == p["id"] && s["isArchived"] != true)
                        .map(|s| fields(s, &["id", "name"]))
                        .collect(),
                );
                project
            })
            .collect();
        let labels: Vec<_> = rows(&self.get("/labels").await?["labels"])
            .iter()
            .map(|l| fields(l, &["name", "isFavorite"]))
            .collect();
        let filters: Vec<_> = rows(&self.get("/filters").await?["filters"])
            .iter()
            .map(|f| fields(f, &["id", "name", "query"]))
            .collect();
        Ok(json!({"projects":projects,"labels":labels,"filters":filters}))
    }
    async fn list(&self, args: &Value, search: bool) -> Result<Value> {
        let mut out = json!({});
        let mut tasks = Vec::new();
        let mut limit = args["limit"].as_u64().unwrap_or(50) as usize;
        if search {
            let q = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("q", text(&args["query"]))
                .finish();
            let results = self.get(&format!("/search?{q}")).await?;
            tasks.extend(
                rows(&results["results"])
                    .iter()
                    .map(|hit| self.present(&hit["task"])),
            );
            limit = tasks.len();
        } else if args["view"] == "filter" {
            let filter = id(&args["filterId"])?;
            let data = self
                .get(&format!("/filters/{filter}/tasks?today={}", self.today))
                .await?;
            if let Some(error) = data["error"].as_str() {
                // About the account, so it never quotes the query.
                return Err(refused(if data["accountLimit"] == true {
                    error
                } else {
                    "This saved filter cannot be run."
                }));
            }
            let mut seen = std::collections::HashSet::new();
            let mut groups = vec![];
            for group in rows(&data["groups"]) {
                let mut ids = vec![];
                for t in rows(&group["tasks"]) {
                    ids.push(&t["id"]);
                    if seen.insert(text(&t["id"])) {
                        tasks.push(self.present(t));
                    }
                }
                groups.push(json!({"title":group["title"],"taskIds":ids}));
            }
            out = json!({"today":self.today,"filter":fields(&data["filter"],&["id","name","query"]),"groups":groups});
        } else {
            let view = text(&args["view"]);
            let query = {
                let mut query = url::form_urlencoded::Serializer::new(String::new());
                query
                    .append_pair("view", view)
                    .append_pair("today", &self.today.to_string());
                if view == "project" {
                    query.append_pair("projectId", &id(&args["projectId"])?.to_string());
                }
                if view == "label" {
                    query.append_pair("label", text(&args["label"]));
                }
                if args["completed"] == true && !matches!(view, "today" | "upcoming") {
                    query.append_pair("completed", "true");
                }
                query.finish()
            };
            let data = self.get(&format!("?{query}")).await?;
            out["today"] = json!(self.today);
            if matches!(view, "today" | "upcoming") {
                let days = if view == "today" {
                    1
                } else {
                    args["days"].as_i64().unwrap_or(14)
                };
                out["through"] = json!(self.today + chrono::Duration::days(days - 1));
            }
            for t in rows(&data["tasks"]) {
                if out["through"].is_string()
                    && (t["due"].is_null() || text(&t["due"]["date"]) > text(&out["through"]))
                {
                    continue;
                }
                tasks.push(self.present(t));
            }
        }
        out["total"] = json!(tasks.len());
        out["more"] = json!(tasks.len().saturating_sub(limit));
        tasks.truncate(limit);
        out["tasks"] = Value::Array(tasks);
        Ok(out)
    }
    async fn detail(&self, args: &Value) -> Result<Value> {
        let id = id(&args["taskId"])?;
        let task = self.get(&format!("/{id}")).await?;
        let mut out = json!({"today":self.today,"task":self.present(&task["task"]),"comments":[],"subtasks":[],"commentNote":null});
        if task["task"]["subtasks"]["total"]
            .as_u64()
            .unwrap_or_default()
            > 0
        {
            let children = self
                .get(&format!("?view=subtasks&parentTaskId={id}"))
                .await?;
            out["subtasks"] = Value::Array(
                rows(&children["tasks"])
                    .iter()
                    .map(|t| self.present(t))
                    .collect(),
            );
        }
        if args["includeComments"] != false {
            if let Ok(list) = self.get(&format!("/{id}/comments")).await {
                let all = rows(&list["comments"]);
                out["comments"] = Value::Array(
                    all[all.len().saturating_sub(30)..]
                        .iter()
                        .map(|c| {
                            let mut item = fields(c, &["id", "postedAt", "mine"]);
                            item["content"] = json!(clip(&c["content"], 1000));
                            item["attachment"] = if c["attachment"].is_object() {
                                fields(&c["attachment"], &["resourceType", "name"])
                            } else {
                                Value::Null
                            };
                            item
                        })
                        .collect(),
                );
                out["commentNote"] = list["notice"].clone();
                if out["commentNote"].is_null() && list["todoist"] != "ready" {
                    out["commentNote"] = json!("Comments are unavailable for this task.");
                }
            } else {
                out["commentNote"] = json!("Could not load comments.");
            }
        }
        Ok(out)
    }
}

impl Tasks {
    async fn change(
        &self,
        reader: &PgPool,
        writer: Writer,
        user: &User,
        name: &str,
        mut args: Value,
    ) -> Result<Value> {
        let mut today = self.today;
        let (method, path) = match name {
            "add_task" => {
                if let Some(text) = args["text"].as_str() {
                    if args.get("content").is_some() {
                        return Err(invalid());
                    }
                    let mut typed = crate::public::app_tasks::quick::resolve(
                        reader,
                        user,
                        writer,
                        text,
                        today,
                        &Default::default(),
                    )
                    .await
                    // Any text is fine, so only reading the account's lists fails.
                    .map_err(|r| match crate::public::contract::busy(&r) {
                        Some(_) => Repeat::Safe.tool(),
                        None => refused("Could not process this task."),
                    })?;
                    args["content"] = typed["title"].take();
                    if args.get("due").is_none() && !typed["due"].is_null() {
                        if !self.saved {
                            return Err(refused("Send an explicit due date for this account."));
                        }
                        args["due"] = json!({"date":typed["due"]["date"]});
                        if typed["due"]["time"].is_string() {
                            args["due"]["time"] = typed["due"]["time"].take();
                        }
                        if typed["due"]["recurrence"].is_string() {
                            args["due"]["repeat"] = typed["due"]["recurrence"].take();
                        }
                    }
                    if args.get("projectId").is_none()
                        && args.get("parentTaskId").is_none()
                        && typed["projectId"].is_string()
                    {
                        args["projectId"] = typed["projectId"].take();
                    }
                    if args.get("labels").is_none() {
                        args["labels"] = typed["labels"].take();
                    }
                    if args.get("priority").is_none()
                        && let Some(p) = typed["priority"].as_u64()
                    {
                        args["priority"] = json!(format!("p{p}"));
                    }
                }
                if text(&args["content"]).trim().is_empty() {
                    return Err(invalid());
                }
                (Method::POST, String::new())
            }
            "update_task" => (Method::PATCH, format!("/{}", id(&args["taskId"])?)),
            "complete_task" => {
                let id = id(&args["taskId"])?;
                if !self.saved {
                    if let Some(date) = args["today"].as_str() {
                        today = date.parse().map_err(|_| invalid())?;
                    } else if args["forever"] != true
                        && self.get(&format!("/{id}")).await?["task"]["due"]["isRecurring"] == true
                    {
                        return Err(refused(
                            "Send today as YYYY-MM-DD to complete a recurring task.",
                        ));
                    }
                }
                args["now"] = json!(self.now);
                (Method::POST, format!("/{id}/close"))
            }
            "reopen_task" => (Method::POST, format!("/{}/reopen", id(&args["taskId"])?)),
            _ => return Err(invalid()),
        };
        if let Some(word) = args["priority"].as_str() {
            let priority = match word {
                "p1" => 4,
                "p2" => 3,
                "p3" => 2,
                "p4" => 1,
                _ => return Err(invalid()),
            };
            args["priority"] = json!(priority);
        }
        if args["due"].is_object() {
            let due = &mut args["due"];
            if due["repeat"].is_string() {
                if !self.saved && !due["date"].is_string() {
                    return Err(refused("Send due.date to anchor this repeat."));
                }
                due["string"] = due.as_object_mut().unwrap().remove("repeat").unwrap();
            } else if !due["date"].is_string() {
                return Err(invalid());
            }
        }
        if args["deadline"].is_string() {
            args["deadline"] = json!({"date":args["deadline"]});
        }
        if let Some(v) = args.as_object_mut().unwrap().remove("version") {
            args["expectedVersion"] = v;
        }
        for k in ["text", "taskId"] {
            args.as_object_mut().unwrap().remove(k);
        }
        for k in ["content", "description", "clientRequestId"] {
            if let Some(s) = args[k].as_str() {
                args[k] = json!(s.trim());
            }
        }
        args["today"] = json!(today);
        let (status, body) = self.request(method, &path, args).await?;
        let task = &body["task"];
        if task["id"].is_null() {
            return Err(failed());
        }
        let mut out = json!({"task":self.present(task)});
        if name == "add_task" {
            out["replayed"] = json!(status != 201);
        }
        if name == "complete_task" {
            out["completion"] = if body["completion"].is_object() {
                fields(
                    &body["completion"],
                    &["id", "completedAt", "closed", "nextDue"],
                )
            } else {
                Value::Null
            };
        }
        Ok(out)
    }
}

pub(super) async fn run(
    reader: &PgPool,
    db: &PgPool,
    user_id: &str,
    name: &str,
    args: Value,
) -> Result<Value> {
    let user = User { id: user_id.into() };
    let writer = Writer(Some(db.clone()));
    let unread = |e| match state(&e).as_deref() {
        Some(BUSY) => Repeat::Safe.tool(),
        _ => failed(),
    };
    let zone = match zones::stored_zone(reader, user_id).await.map_err(unread)? {
        Some(stored) => zones::zone_name(reader, &stored).await.map_err(unread)?,
        None => None,
    };
    let (today, now) = sqlx::query_as::<_, (NaiveDate, String)>(
        "SELECT (now() AT TIME ZONE $1)::date, to_char(now() AT TIME ZONE $1,'HH24:MI')",
    )
    .bind(zone.as_deref().unwrap_or("UTC"))
    .persistent(*crate::database::PREPARE)
    .fetch_one(reader)
    .await
    .map_err(unread)?;
    let saved = zone.is_some();
    let api = crate::public::task_api()
        .layer(Extension(writer.clone()))
        .layer(Extension(user.clone()))
        .with_state(reader.clone());
    let mut context = Tasks {
        api,
        today,
        now,
        saved,
        projects: Value::Null,
        sections: Value::Null,
    };
    context.projects = context.get("/projects").await?["projects"].take();
    context.sections = context.get("/sections").await?["sections"].take();
    let mut data = match name {
        "list_task_projects" => context.places(&args).await?,
        "list_tasks" | "search_tasks" => context.list(&args, name == "search_tasks").await?,
        "get_task" => context.detail(&args).await?,
        _ => context.change(reader, writer, &user, name, args).await?,
    };
    if let Some(zone) = zone {
        localize(reader, &zone, &mut data).await;
    }
    let mut msg = match name {
        "list_task_projects" => format!("{} projects.", rows(&data["projects"]).len()),
        "get_task" => "Task with subtasks and comments.".to_owned(),
        "list_tasks" | "search_tasks" => {
            format!("{} tasks, {} more not shown.", data["total"], data["more"])
        }
        "add_task" if data["replayed"] == true => "Already added with this clientRequestId.".into(),
        "add_task" => "Task added.".into(),
        "update_task" => "Task updated.".into(),
        "complete_task" if data["task"]["checked"] == false => {
            "Completed this occurrence. The task repeats.".into()
        }
        "complete_task" => "Task completed.".into(),
        _ => "Task reopened.".into(),
    };
    if !saved && name != "list_task_projects" {
        msg.push_str(&format!(
            " No time zone is saved. Today is the UTC day, {today}."
        ));
    }
    Ok(tool(msg, &data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, http::StatusCode, routing::post};

    #[tokio::test]
    async fn a_busy_database_is_not_a_failure() {
        // Nothing listens there, so the wait for a connection ends without one.
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(20))
            .connect_lazy("postgres://127.0.0.1:1/busy")
            .unwrap();
        let reply = run(&pool, &pool, "me", "list_tasks", json!({"view":"today"})).await;
        assert_eq!(reply.unwrap_err(), Repeat::Safe.tool());

        let api = crate::public::task_api()
            .layer(Extension(Writer(Some(pool.clone()))))
            .layer(Extension(User { id: "me".into() }))
            .with_state(pool);
        let tasks = Tasks {
            api,
            today: NaiveDate::default(),
            now: String::new(),
            saved: true,
            projects: Value::Null,
            sections: Value::Null,
        };
        for path in ["/projects", "/sections", "?view=inbox"] {
            let reply = tasks.get(path).await;
            assert_eq!(reply.unwrap_err(), Repeat::Safe.tool(), "{path}");
        }
    }

    #[tokio::test]
    async fn an_account_without_room_or_in_line_is_told_so() {
        let room = "Your account can't hold more tasks.";
        let reply = async move || (StatusCode::FORBIDDEN, Json(json!({"error":room})));
        let tasks = Tasks {
            api: Router::new().route("/api/tasks", post(reply)),
            today: NaiveDate::default(),
            now: String::new(),
            saved: true,
            projects: Value::Null,
            sections: Value::Null,
        };
        let sent = tasks.request(Method::POST, "", json!({"content":"One"}));
        assert_eq!(sent.await.unwrap_err(), refused(room));

        let busy = async || StatusCode::SERVICE_UNAVAILABLE;
        let tasks = Tasks {
            api: Router::new().route("/api/tasks", post(busy)),
            ..tasks
        };
        let sent = tasks.request(Method::POST, "", json!({"content":"One"}));
        let told = sent.await.unwrap_err().to_string();
        assert!(told.contains("may already be saved") && told.contains("send the same one"));

        // The text of a task is read with the account's lists.
        let busy = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(20))
            .connect_lazy("postgres://127.0.0.1:1/offline")
            .unwrap();
        let user = User { id: "me".into() };
        let add = async || {
            let (writer, text) = (Writer(None), json!({"text":"Water the plants"}));
            let added = tasks.change(&busy, writer, &user, "add_task", text);
            added.await.unwrap_err()
        };
        assert_eq!(add().await, Repeat::Safe.tool());
        busy.close().await;
        assert_eq!(add().await, refused("Could not process this task."));
    }
}
