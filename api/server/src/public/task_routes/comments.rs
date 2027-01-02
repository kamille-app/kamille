//! Read-through cache and provider-first edits. A partial refresh never erases
//! comments. A provider command key survives both an OAuth retry and a lost reply.
use super::*;
use crate::public::week::todoist::client::{Error, Token, outcome};
use chrono::Utc;
use kamille_api::todoist_note::note;
use kamille_platform::outside;
use sha2::{Digest, Sha256};
use tokio::time::{Duration, Instant, timeout, timeout_at};
use url::Url;

const RECONNECT: &str = "Reconnect Todoist to see new comments and add your own.";
const STALE: &str = "Couldn't reach Todoist. Showing comments from the last sync.";

pub(in crate::public) struct Thread<'a> {
    pub(in crate::public) db: &'a PgPool,
    pub(in crate::public) user: &'a str,
    pub(in crate::public) task: Uuid,
    pub(in crate::public) comment: Option<Uuid>,
    pub(in crate::public) receipt: Option<(Uuid, &'a str)>,
}

pub(crate) fn display(row: &Value, app: bool) -> Value {
    let a = &row["attachment"];
    let attachment=a["fileUrl"].as_str().or_else(||a["url"].as_str()).and_then(|link|{
        let url=Url::parse(link).ok()?;
        if !matches!(url.scheme(),"https"|"http"){return None;}
        let host=url.host_str()?;
        let name=a["fileName"].as_str().or_else(||a["title"].as_str()).unwrap_or(host.trim_start_matches("www."));
        Some(json!({(if app {"type"}else{"resourceType"}):a["resourceType"],"name":name,"url":link}))
    });
    json!({"id":row["id"],"content":row["content"],"postedAt":row["postedAt"],(if app {"isMine"}else{"mine"}):row["mine"],"attachment":attachment})
}
fn render(data: &Value, app: bool, issue: Option<Error>) -> Response {
    let list: Vec<_> = data["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| display(row, app))
        .collect();
    let (state, notice) = match issue {
        Some(Error::Reconnect) => ("reconnect", Some(RECONNECT)),
        Some(_) => ("ready", Some(STALE)),
        None => ("ready", None),
    };
    Json(if app {json!({"availability":if state=="ready" {"ready"} else {"todoist_reconnect"},"isStale":notice.is_some(),"items":list,"nextCursor":null})}
    else {json!({"todoist":state,"notice":notice,"comments":list})}).into_response()
}

fn problem(app: bool, code: &str) -> Response {
    use StatusCode as S;
    let (status, key, msg) = match code {
        "task_not_found" => (S::NOT_FOUND, "not_found", "Task not found."),
        "comment_not_found" => (S::NOT_FOUND, "not_found", "Comment not found."),
        "not_connected" => (
            S::CONFLICT,
            "todoist_not_connected",
            "Connect Todoist to comment on tasks.",
        ),
        "reconnect" => (S::CONFLICT, "todoist_reconnect", RECONNECT),
        "not_synced" => (
            S::CONFLICT,
            "todoist_not_synced",
            "This task hasn't reached Todoist yet. Try again in a moment.",
        ),
        "not_mine" => (
            S::FORBIDDEN,
            "forbidden",
            "Only your own comments can be changed.",
        ),
        "idempotency_key_reused" => (
            S::CONFLICT,
            "idempotency_key_reused",
            "This Idempotency-Key belongs to another request.",
        ),
        "refused" => (
            S::CONFLICT,
            "not_allowed",
            "Todoist doesn't save this comment.",
        ),
        "delete_refused" => (
            S::CONFLICT,
            "not_allowed",
            "Todoist doesn't delete this comment.",
        ),
        "offline" => (
            S::BAD_GATEWAY,
            "todoist_unavailable",
            "Todoist didn't save the comment. Try again.",
        ),
        "delete_offline" => (
            S::BAD_GATEWAY,
            "todoist_unavailable",
            "Todoist didn't delete the comment. Try again.",
        ),
        _ => {
            return if app {
                Contract::App.error(S::SERVICE_UNAVAILABLE)
            } else {
                unavailable()
            };
        }
    };
    let body = if app {
        json!({"error":{"code":key,"message":msg}})
    } else if status == S::NOT_FOUND {
        json!({"error":msg.trim_end_matches('.')})
    } else if status == S::BAD_GATEWAY {
        json!({"error":msg,"code":"todoist_failed"})
    } else if key.starts_with("todoist_") {
        json!({"error":msg,"code":key})
    } else {
        json!({"error":msg})
    };
    (status, Json(body)).into_response()
}

fn placeholder(command: Uuid) -> Uuid {
    let bytes = Sha256::digest(command.to_string().as_bytes());
    let mut v = [0; 16];
    v.copy_from_slice(&bytes[..16]);
    v[6] = 0x40 | (v[6] & 0x0f);
    v[8] = 0x80 | (v[8] & 0x0f);
    Uuid::from_bytes(v)
}

fn endpoint(id: &str) -> Result<Url, Error> {
    if matches!(id, "." | ".." | "") {
        return Err(Error::Unreachable);
    }
    let mut url = Url::parse(outside::service("https://api.todoist.com/api/v1/comments"))
        .map_err(|_| Error::Unreachable)?;
    url.path_segments_mut()
        .map_err(|_| Error::Unreachable)?
        .push(id);
    Ok(url)
}
/// The comment that Todoist answers with, if it is the one that was asked for.
fn shown(reply: &Value, remote: &str, scope: &Value) -> Result<Value, Error> {
    note(reply)
        .filter(|n| {
            n["deleted"] == false
                && n["id"] == remote
                && n["task"] == scope["task"]
                && n["at"].is_string()
        })
        .ok_or(Error::Unreachable)
}
impl Thread<'_> {
    async fn query(&self, action: &str, payload: Value, app: bool) -> Result<Value, Response> {
        let db = self.db.clone();
        let user = self.user.to_owned();
        let (task, comment) = (self.task, self.comment);
        let action = action.to_owned();
        let (key, hash) = self
            .receipt
            .map(|(key, hash)| (key, hash.to_owned()))
            .unzip();
        // It locks the task, like the account's other changes, so it lines up
        // with them. The requests to Todoist between these steps do not.
        let step = async move {
            sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_task_thread($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(task)
            .bind(comment)
            .bind(action)
            .bind(payload)
            .bind(key)
            .bind(hash)
            .persistent(*crate::database::PREPARE)
            .fetch_one(&db)
            .await
        };
        let missed = |why: Missed| if app { why.app() } else { missed(why) };
        let result = lane::run(self.user, step)
            .await
            .map_err(missed)?
            .map_err(|e| match e.into() {
                Missed::Busy => missed(Missed::Busy),
                Missed::Failed => problem(app, "database"),
            })?;
        if let Some(code) = result["code"].as_str() {
            return Err(problem(app, code));
        }
        Ok(result)
    }
    async fn token(&self, scope: &Value) -> Result<Token, Error> {
        let token = Token::load(self.db, self.user, None).await?;
        if scope["account"].as_str().and_then(parse_uuid) != Some(token.account) {
            return Err(Error::Reconnect);
        }
        Ok(token)
    }
    async fn fetch(&self, data: &Value) -> Result<Vec<Value>, Error> {
        let mut token = self.token(data).await?;
        let task = data["task"].as_str().ok_or(Error::Unreachable)?;
        let mut cursor = None;
        let mut notes = vec![];
        for _ in 0..5 {
            let mut query = vec![("task_id", task), ("limit", "200")];
            if let Some(page) = cursor.as_deref() {
                query.push(("cursor", page));
            }
            let response = token
                .request(self.db, self.user, |c| {
                    c.get(outside::service("https://api.todoist.com/api/v1/comments"))
                        .query(&query)
                })
                .await?;
            let rows = response["results"]
                .as_array()
                .filter(|rows| rows.len() <= 200)
                .ok_or(Error::Unreachable)?;
            for row in rows {
                let entry = note(row)
                    .filter(|v| v["task"] == task)
                    .ok_or(Error::Unreachable)?;
                notes.push(entry);
            }
            match &response["next_cursor"] {
                Value::Null => return Ok(notes),
                Value::String(s) if s.is_empty() => return Ok(notes),
                Value::String(s) if s.len() <= 4096 => cursor = Some(s.clone()),
                _ => return Err(Error::Unreachable),
            }
        }
        Err(Error::Unreachable)
    }
    async fn read(&self, app: bool) -> Result<Response, Response> {
        let mut data = self.query("read", json!({}), app).await?;
        let result = timeout(Duration::from_secs(5), self.fetch(&data))
            .await
            .unwrap_or(Err(Error::Unreachable));
        let issue = match result {
            Err(err) => Some(err),
            Ok(notes) => {
                data.as_object_mut().unwrap().remove("items");
                data["notes"] = json!(notes);
                data = self.query("read", data, app).await?;
                (data["stale"] == true).then_some(Error::Unreachable)
            }
        };
        Ok(render(&data, app, issue))
    }

    async fn change(
        &self,
        scope: &Value,
        action: &str,
        content: &str,
        command: Uuid,
        keyed: bool,
    ) -> Result<Value, Error> {
        // Half a second less than the whole change gets, so that the answer knows what was saved.
        let end = Instant::now() + Duration::from_secs(7);
        let mut token = self.token(scope).await?;
        if action == "add" {
            let temp = placeholder(command);
            let commands=json!([{"type":"note_add","uuid":command,"temp_id":temp,"args":{"item_id":scope["task"],"content":content}}]).to_string();
            let reply = token
                .request(self.db, self.user, |c| {
                    c.post(outside::service("https://api.todoist.com/api/v1/sync"))
                        .timeout(Duration::from_secs(5))
                        .form(&[("commands", &commands)])
                })
                .await?;
            outcome(&reply, &command.to_string())?;
            let remote = reply["temp_id_mapping"][temp.to_string()]
                .as_str()
                .ok_or(Error::Unreachable)?;
            let read = async {
                let url = endpoint(remote)?;
                let reply = token
                    .request(self.db, self.user, |c| {
                        c.get(url.clone()).timeout(Duration::from_secs(2))
                    })
                    .await?;
                if reply["is_deleted"] == true {
                    return Err(Error::Gone);
                }
                shown(&reply, remote, scope)
            };
            // Todoist has the comment now, and a repeat could add another one. So nothing that
            // fails from here on may ask for that. The next read brings Todoist's own version.
            return match timeout_at(end, read).await {
                Ok(Ok(note)) => Ok(note),
                // Todoist confirms a key that it knows once more, also when the comment was
                // deleted since. Only a comment without a key has surely just been made. With
                // one, a repeat adds no other comment, so it is safe to say that it is not there.
                Ok(Err(Error::Gone)) if keyed => Err(Error::Gone),
                _ => Ok(
                    json!({"id":remote,"task":scope["task"],"deleted":false,"content":content,
                    "author":scope["uid"],"at":Utc::now(),"attachment":null}),
                ),
            };
        }
        let remote = scope["remote"].as_str().ok_or(Error::Unreachable)?;
        let url = endpoint(remote)?;
        let reply = token
            .request(self.db, self.user, |c| match action {
                "edit" => c.post(url.clone()).json(&json!({"content":content})),
                _ => c.delete(url.clone()),
            })
            .await?;
        if action == "delete" {
            return Ok(Value::Null);
        }
        shown(&reply, remote, scope)
    }

    pub(in crate::public) async fn write(
        &self,
        action: &str,
        content: &str,
        client_id: Option<Uuid>,
    ) -> Result<Response, Response> {
        let app = self.receipt.is_some();
        let delete = action == "delete";
        let keyed = app || client_id.is_some() || action != "add";
        let mut scope = self.query(action, json!({}), app).await?;
        if scope["replayed"] != true {
            if action == "edit" && scope["content"] == content {
                scope["unchanged"] = json!(content);
            } else {
                let command = self
                    .receipt
                    .map(|r| r.0)
                    .or(client_id)
                    .unwrap_or_else(Uuid::new_v4);
                let result = timeout(
                    Duration::from_millis(7500),
                    self.change(&scope, action, content, command, keyed),
                )
                .await
                .unwrap_or(Err(Error::Unreachable));
                match result {
                    Ok(note) => scope["note"] = note,
                    Err(Error::Gone) if action != "add" => scope["gone"] = json!(true),
                    Err(err) => {
                        return Err(problem(
                            app,
                            match err {
                                Error::Gone => "comment_not_found",
                                Error::Reconnect => "reconnect",
                                Error::Refused if delete => "delete_refused",
                                Error::Refused => "refused",
                                Error::Unreachable | Error::Waited if delete => "delete_offline",
                                Error::Unreachable | Error::Waited => "offline",
                            },
                        ));
                    }
                }
            }
            // Todoist has the comment now. Without a key a repeat would add
            // another one, so do not ask for that.
            scope = self.query(action, scope, app).await.map_err(|answer| {
                match answer.headers().get(header::RETRY_AFTER) {
                    Some(_) if !keyed => unavailable(),
                    _ => answer,
                }
            })?;
        }
        let mut response = if delete {
            if app {
                StatusCode::NO_CONTENT.into_response()
            } else {
                Json(json!({"ok":true})).into_response()
            }
        } else {
            let item = display(&scope["items"][0], app);
            let status = if action == "add" {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (
                status,
                Json(if app { item } else { json!({"comment":item}) }),
            )
                .into_response()
        };
        if scope["replayed"] == true {
            response.headers_mut().insert(
                "idempotency-replayed",
                axum::http::HeaderValue::from_static("true"),
            );
        }
        Ok(response)
    }
}

pub(in crate::public) async fn get(
    pool: State<PgPool>,
    user: Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    path: Path<String>,
    uri: Uri,
) -> Result<Response, Response> {
    let app = uri.path().starts_with("/api/v1/");
    let task = parse_uuid(&path).ok_or_else(|| problem(app, "task_not_found"))?;
    let owner = user.id.clone();
    let response = task_activity::comments(pool, user, path, uri)
        .await
        .map_err(IntoResponse::into_response)?;
    if response.status() != StatusCode::NO_CONTENT {
        return Ok(response);
    }
    Thread {
        db: &writer.ok_or_else(|| problem(app, "database"))?,
        user: &owner,
        task,
        comment: None,
        receipt: None,
    }
    .read(app)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_reuse_the_typescript_temporary_id() {
        let key = Uuid::parse_str("11223344-5566-4788-9abc-001122334455").unwrap();
        assert_eq!(
            placeholder(key).to_string(),
            "94bfbaed-3fd6-4f10-881a-16c355c1af38"
        );
        assert!(endpoint("..").is_err());
        assert_eq!(
            endpoint("abc/def").unwrap().path(),
            "/api/v1/comments/abc%2Fdef"
        );
    }
    #[test]
    fn web_and_mobile_do_not_return_provider_identifiers() {
        let mut item = json!({"id":"local","remote":"provider","postedUid":"private","content":"hello","mine":true,"attachment":{"resourceType":"link","url":"https://www.example.org/a"}});
        let web = display(&item, false);
        assert_eq!(web["attachment"]["name"], "example.org");
        assert_eq!(web["mine"], true);
        assert!(web.get("remote").is_none());
        let app = display(&item, true);
        assert_eq!(app["isMine"], true);
        assert_eq!(app["attachment"]["type"], "link");
        assert!(app.get("postedUid").is_none());
        item["attachment"]["url"] = json!("javascript:example()");
        assert_eq!(display(&item, true)["attachment"], Value::Null);
    }
}
