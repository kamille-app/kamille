use super::*;
use crate::todoist_stats;

use crate::todoist_note::note;
fn key(kind: &str, id: &Value, rows: &[Value]) -> Option<String> {
    match kind {
        "today" | "upcoming" => Some(kind.to_owned()),
        "project" | "label" | "filter" => {
            let reference = remote_id(id)?;
            let row = rows.iter().find(|v| {
                v["kind"] == kind && v["remote"] == reference && v["deleted_at"].is_null()
            })?;
            if row["is_inbox"] == true {
                return Some("inbox".into());
            }
            Some(format!(
                "{kind}:{}",
                text(&row[if kind == "label" { "name" } else { "id" }])?
            ))
        }
        _ => None,
    }
}
fn view(raw: &Value) -> Value {
    let field = |name: &str, allowed: &[&str]| {
        text(&raw[name])
            .map(str::to_lowercase)
            .filter(|s| raw["is_deleted"] != true && allowed.contains(&s.as_str()))
    };
    let sort = field(
        "sorted_by",
        &[
            "alphabetically",
            "due_date",
            "added_date",
            "deadline",
            "priority",
            "project",
        ],
    );
    let order = sort
        .as_ref()
        .and_then(|_| field("sort_order", &["asc", "desc"]));
    json!({"groupedBy":field("grouped_by",&["due_date","added_date","deadline","priority","label","project"]),"sortedBy":sort,"sortOrder":order,"showCompleted":raw["is_deleted"]!=true&&raw["show_completed_tasks"]==true})
}
impl Run<'_> {
    pub(super) async fn extras(&self, c: &mut PgConnection, data: &Value) -> Result<bool, ()> {
        let mut changed = false;
        if data["notes"].is_array() {
            let notes = array(&data["notes"])
                .iter()
                .filter_map(note)
                .collect::<Vec<_>>();
            let keep = notes.iter().map(|n| &n["id"]).collect::<Vec<_>>();
            let complete = array(&data["items"])
                .iter()
                .filter(|v| {
                    data["full_sync"] == true && v["is_deleted"] != true && v["checked"] != true
                })
                .filter_map(|v| remote_id(&v["id"]))
                .collect::<Vec<_>>();
            changed = !notes.is_empty() || !complete.is_empty();
            self.step(
                c,
                "notes",
                json!({"notes":notes,"keep":keep,"complete":complete}),
            )
            .await?;
        }
        if !array(&data["view_options"]).is_empty() {
            let rows = self.step(c, "snapshot", json!({})).await?;
            let edits = array(&data["view_options"])
                .iter()
                .filter_map(|v| {
                    let name = key(
                        &text(&v["view_type"])?.to_lowercase(),
                        &v["object_id"],
                        array(&rows),
                    )?;
                    Some(json!({"key":name,"state":view(v)}))
                })
                .collect::<Vec<_>>();
            changed |= !edits.is_empty();
            self.step(c, "options", json!({"edits":edits})).await?;
        }
        Ok(changed)
    }
    pub(super) async fn send_views(&mut self) -> Result<(), ()> {
        let (views, rows) = {
            let mut c = self.db.acquire().await.map_err(|_| ())?;
            let views = self.step(&mut c, "views", json!({})).await?;
            if array(&views)
                .iter()
                .all(|v| v["todoist_version"] == v["version"])
            {
                return Ok(());
            }
            (views, self.step(&mut c, "snapshot", json!({})).await?)
        };
        let mut commands = vec![];
        let mut edits = vec![];
        for v in array(&views) {
            if v["todoist_version"] == v["version"] {
                continue;
            }
            let Some(k) = text(&v["view_key"]) else {
                continue;
            };
            let mut args = if matches!(k, "today" | "upcoming") {
                json!({"view_type":k})
            } else {
                let Some(row) = array(&rows).iter().find(|r| {
                    key(text(&r["kind"]).unwrap_or(""), &r["remote"], array(&rows)).as_deref()
                        == Some(k)
                }) else {
                    continue;
                };
                json!({"view_type":row["kind"],"object_id":row["remote"]})
            };
            let state = json!({"groupedBy":v["grouped_by"],"sortedBy":v["sorted_by"],"sortOrder":if v["sorted_by"].is_null(){&Value::Null}else{&v["sort_order"]},"showCompleted":v["show_completed"]});
            let prior = if v["todoist_state"].is_object() {
                v["todoist_state"].clone()
            } else {
                view(&Value::Null)
            };
            let mut edit = json!({"state":state,"version":v["version"],"id":v["id"]});
            for (name, field) in [
                ("groupedBy", "grouped_by"),
                ("sortedBy", "sorted_by"),
                ("sortOrder", "sort_order"),
                ("showCompleted", "show_completed_tasks"),
            ] {
                if state[name] != prior[name]
                    && (name != "sortOrder" || !state["sortedBy"].is_null())
                {
                    args[field] = state[name].clone();
                    edit["uuid"] = json!(Uuid::new_v4());
                }
            }
            if !edit["uuid"].is_null() {
                commands.push(json!({"type":"view_options_set","uuid":edit["uuid"],"args":args}))
            }
            edits.push(edit);
            if commands.len() == 100 {
                break;
            }
        }
        if !commands.is_empty() {
            let answer = self
                .request(&[("commands", json!(commands).to_string())])
                .await?;
            edits.retain(|v| {
                text(&v["uuid"]).is_none_or(|id| {
                    let accepted = answer["sync_status"][id] == "ok";
                    if !accepted {
                        self.failed += 1
                    }
                    accepted
                })
            });
        }
        let mut c = self.db.acquire().await.map_err(|_| ())?;
        self.step(&mut c, "options", json!({"edits":edits})).await?;
        Ok(())
    }
    pub(super) async fn karma(&self) -> Result<(), ()> {
        let mut stats = todoist_stats::parse(&self.request(&[]).await?).ok_or(())?;
        let mut tx = self.db.begin().await.map_err(|_| ())?;
        let old = self.step(&mut tx, "karma", json!({})).await?;
        stats["weekLog"] = todoist_stats::merge(&old["weekLog"], &stats);
        self.step(&mut tx, "karma", json!({"stats":stats})).await?;
        tx.commit().await.map_err(|_| ())
    }
}
