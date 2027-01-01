//! Live Todoist history uses the same local task and project links as sync.
//! Provider IDs are scoped to the owner before resolving links or titles.
use super::*;
use crate::public::{
    contract::Repeat,
    week::todoist::client::{Error, Token},
};
use chrono::{Days, NaiveDateTime};
use kamille_platform::outside;
use tokio::time::{Duration, Instant, timeout_at};

fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty())
}
fn id(value: &Value) -> Option<String> {
    text(value)
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|n| n.to_string()))
}
fn due(value: &Value) -> Option<&str> {
    text(value)
        .or_else(|| text(&value["datetime"]))
        .or_else(|| text(&value["date"]))
}
fn changed(kind: &str, fields: &Value) -> Value {
    let named = matches!(kind, "project" | "section");
    if kind != "task" && !named {
        return Value::Null;
    }
    let (prev, current) = if named {
        ("last_name", "name")
    } else {
        ("last_content", "content")
    };
    if let Some(from) = text(&fields[prev])
        && Some(from) != text(&fields[current])
    {
        return json!({"kind":"renamed","from":from});
    }
    if !named {
        if fields.get("due_date").is_some() || fields.get("last_due_date").is_some() {
            let to = due(&fields["due_date"]).or_else(|| due(&fields["due"]));
            if to != due(&fields["last_due_date"]) {
                return json!({"kind":"due","to":to});
            }
        } else if fields.get("description").is_some() || fields.get("last_description").is_some() {
            return match text(&fields["description"]) {
                None => json!({"kind":"descriptionRemoved"}),
                Some(to) => {
                    json!({"kind":"description","to":to,"added":text(&fields["last_description"]).is_none()})
                }
            };
        }
    }
    Value::Null
}
fn event(row: &Value) -> Option<(NaiveDateTime, Value)> {
    let kind = match row["object_type"].as_str()? {
        "item" | "task" => "task",
        "note" | "comment" => "comment",
        v @ ("project" | "section") => v,
        _ => return None,
    };
    let action = row["event_type"].as_str()?;
    if !matches!(
        action,
        "added"
            | "updated"
            | "completed"
            | "uncompleted"
            | "deleted"
            | "moved"
            | "archived"
            | "unarchived"
            | "shared"
            | "left"
    ) {
        return None;
    }
    let object = id(&row["object_id"])?;
    let at = DateTime::parse_from_rfc3339(text(&row["event_date"])?)
        .ok()?
        .to_utc();
    let stamp = at.to_rfc3339_opts(SecondsFormat::Millis, true);
    let key = id(&row["id"]).unwrap_or_else(|| format!("{object}:{action}@{stamp}"));
    let extra = &row["extra_data"];
    let content = matches!(kind, "project" | "section")
        .then(|| text(&extra["name"]))
        .flatten()
        .or_else(|| text(&extra["content"]));
    let task = match kind {
        "task" => Some(object.clone()),
        "comment" => id(&row["parent_item_id"]),
        _ => None,
    };
    let (project, name, color) = if kind == "project" {
        (
            Some(object),
            content,
            text(&extra["color"]).or_else(|| text(&extra["parent_project_color"])),
        )
    } else {
        (
            id(&row["parent_project_id"]),
            text(&extra["parent_project_name"]),
            text(&extra["parent_project_color"]),
        )
    };
    let parent = text(&extra["parent_item_content"]).or_else(|| text(&extra["item_content"]));
    Some((
        at.naive_utc(),
        json!({"id":format!("t:{key}"),"event":format!("{kind}:{action}"),"at":stamp,
        "content":content,"task":task,"project":project,"name":name,"color":color.filter(|s|crate::task_list_mutations::color_valid(s)).unwrap_or("charcoal"),
        "parent":parent,"change":if action=="updated"{changed(kind,extra)}else{Value::Null}}),
    ))
}
fn display(row: &Value, local: &Value, app: bool) -> Value {
    let event = row["event"].as_str().unwrap_or("");
    let content = text(&row["content"]).unwrap_or_else(|| match event.split(':').next() {
        Some("task") => local["title"].as_str().unwrap_or("Untitled task"),
        Some("project") => local["project"]["name"]
            .as_str()
            .unwrap_or("Untitled project"),
        Some("section") => "Untitled section",
        _ => "",
    });
    let project = if local["project"].is_object() {
        local["project"].clone()
    } else if row["name"].is_string() {
        json!({"id":null,"name":row["name"],"color":row["color"]})
    } else {
        Value::Null
    };
    let title = if event.starts_with("comment:") {
        text(&row["parent"]).or_else(|| text(&local["title"]))
    } else {
        None
    };
    let mut change = row["change"].clone();
    if app && change.is_object() {
        let kind = match change["kind"].as_str() {
            Some("renamed") => "renamed",
            Some("due") => "due",
            Some("description") if change["added"] == true => "description_added",
            Some("description") => "description_changed",
            _ => "description_removed",
        };
        change = json!({"type":kind,"from":change["from"],"to":change["to"]});
    }
    let event = match (app, event) {
        (true, "project:updated") => "project:renamed",
        (true, "project:shared") => "project:joined",
        _ => event,
    };
    json!({"id":row["id"],"at":row["at"],"event":event,"taskId":local["id"],"project":project,"change":change,
          (if app {"text"}else{"content"}):content,(if app {"taskTitle"}else{"parentContent"}):title,
          "via":(local["via"]==true).then_some(if app {"kamille"} else {"Kamille"})})
}

// One query for the entire page, including completion attribution. A deleted task
// can have historical entries but never a link into somebody else's project.
const LOOKUP: &str = include_str!("history.sql");

fn filters(s: &str) -> String {
    let mut parts = vec![];
    for filter in s.split(',') {
        let v = filter
            .replace("task:", "item:")
            .replace("comment:", "note:")
            .replace(":renamed", ":updated")
            .replace(":joined", ":shared");
        if !parts.contains(&v) {
            parts.push(v);
        }
    }
    json!(parts).to_string()
}

pub(crate) struct Request<'a> {
    pub reader: &'a PgPool,
    pub writer: &'a PgPool,
    pub owner: &'a str,
    pub app: bool,
    pub project: Option<Uuid>,
    pub since: Option<NaiveDateTime>,
    pub until: Option<NaiveDateTime>,
    pub events: Option<&'a str>,
    pub cursor: Option<&'a str>,
}
impl Request<'_> {
    async fn fetch(&self) -> Result<Value, Error> {
        let mut token = Token::load(self.writer, self.owner, None).await?;
        let mut query = vec![
            ("annotate_parents", "true".to_owned()),
            ("limit", "50".to_owned()),
        ];
        if let Some(events) = self.events {
            query.push(("object_event_types", filters(events)));
        }
        if let Some(project) = self.project {
            let link=sqlx::query_scalar::<_,String>("SELECT remote_id FROM todoist_links WHERE user_id=$1 AND kind='project' AND local_id=$2")
                .bind(self.owner).bind(project).persistent(*crate::database::PREPARE).fetch_one(self.reader).await?;
            query.push(("parent_project_id", link));
        }
        if let Some(d) = self.since {
            query.push(("date_from", (d.date() - Days::new(1)).to_string()));
        }
        if let Some(d) = self.until {
            query.push(("date_to", (d.date() + Days::new(1)).to_string()));
        }
        let mut cursor = self
            .cursor
            .and_then(|s| s.strip_prefix("t:"))
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let mut events = vec![];
        let deadline = Instant::now() + Duration::from_secs(7);
        for page in 0..4 {
            let mut params = query.clone();
            if let Some(v) = &cursor {
                params.push(("cursor", v.clone()));
            }
            let response = timeout_at(
                deadline,
                token.request(self.writer, self.owner, |c| {
                    c.get(outside::service(
                        "https://api.todoist.com/api/v1/activities",
                    ))
                    .query(&params)
                }),
            )
            .await;
            let data = match response {
                Ok(r) => r?,
                Err(_) if page > 0 => break,
                Err(_) => return Err(Error::Unreachable),
            };
            let rows = data["results"]
                .as_array()
                .filter(|a| a.len() <= 50)
                .ok_or(Error::Unreachable)?;
            let mut oldest = None;
            for (at, item) in rows.iter().filter_map(event) {
                oldest = Some(at);
                if self.since.is_none_or(|s| at >= s) && self.until.is_none_or(|u| at < u) {
                    events.push(item);
                }
            }
            cursor = text(&data["next_cursor"]).map(str::to_owned);
            if self.since.zip(oldest).is_some_and(|(s, o)| o < s) {
                cursor = None;
            }
            if cursor.is_none() || events.len() >= 50 {
                break;
            }
        }
        let local = sqlx::query_scalar::<_, Value>(LOOKUP)
            .bind(self.owner)
            .bind(json!(events))
            .persistent(*crate::database::PREPARE)
            .fetch_all(self.reader)
            .await?;
        if events.len() != local.len() {
            return Err(Error::Unreachable);
        }
        let entries = events
            .iter()
            .zip(local)
            .map(|(r, l)| display(r, &l, self.app))
            .collect::<Vec<_>>();
        let next = cursor.map(|raw| {
            let s = format!("t:{raw}");
            if self.app {
                task_activity::mobile_cursor(&s)
            } else {
                s
            }
        });
        Ok(if self.app {
            json!({"source":"todoist","needsReconnect":false,"historyDays":token.activity_days,
              "events":task_activity::EVENTS,"items":entries,"nextCursor":next})
        } else {
            json!({"source":"todoist","notice":null,"historyDays":token.activity_days,"supports":"all",
                "entries":entries,"nextCursor":next})
        })
    }
    pub(crate) async fn read(self) -> Option<Response> {
        match self.fetch().await{
            Ok(data)=>Some(Json(data).into_response()),
            Err(Error::Reconnect)=>None,
            Err(Error::Waited)=>Some((if self.app{Contract::App}else{Contract::Web}).busy(Repeat::Safe)),
            Err(_) if self.app=>Some((StatusCode::BAD_GATEWAY,Json(json!({"error":{"code":"todoist_unavailable","message":"Couldn't reach Todoist. Try again."}}))).into_response()),
            Err(_)=>Some(unavailable()),
        }
    }
}

pub(in crate::public) async fn get(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    Query(mut params): Query<Params>,
    uri: Uri,
) -> Result<Response, Response> {
    let mobile = uri.path().starts_with("/api/v1/");
    if !mobile && let Some(error) = query(&mut params, true) {
        return Err(error);
    }
    let db = writer.as_ref().ok_or_else(unavailable)?;
    let reply = task_activity::read_history(&pool, &user, &params, &uri, Some(db))
        .await
        .map_err(IntoResponse::into_response)?;
    if reply.status() == StatusCode::NO_CONTENT {
        return Err(invalid("history", "Invalid history query"));
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_and_comment_events_use_client_vocabulary() {
        assert_eq!(
            filters("project:renamed,task:added,comment:added,project:joined,task:added"),
            r#"["project:updated","item:added","note:added","project:shared"]"#
        );
        let mut row = json!({"object_type":"project","event_type":"updated","object_id":"p","event_date":"2026-01-01T01:00:00+01:00","extra_data":{"last_name":"before","name":"now","color":"unknown"}});
        let (_, v) = event(&row).unwrap();
        let app = display(&v, &Value::Null, true);
        assert_eq!(app["event"], "project:renamed");
        assert_eq!(app["at"], "2026-01-01T00:00:00.000Z");
        assert_eq!(
            app["change"],
            json!({"type":"renamed","from":"before","to":null})
        );
        assert_eq!(app["project"]["color"], "charcoal");
        assert_eq!(display(&v, &Value::Null, false)["event"], "project:updated");
        row["object_type"] = json!("note");
        row["event_type"] = json!("added");
        let (_, v) = event(&row).unwrap();
        let app = display(&v, &json!({"title":"Local task","id":"local"}), true);
        assert_eq!(app["taskId"], "local");
        assert_eq!(app["taskTitle"], "Local task");
        assert!(app.get("parent").is_none());
    }
}
