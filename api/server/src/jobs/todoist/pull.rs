use super::*;
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, HashMap, HashSet};

// Parent links must be in place before children. A corrupt cycle must
// abort the checkpoint rather than turn every child into a root.
pub(super) fn ordered<'a>(rows: &'a [Value], parent: &str) -> Result<Vec<&'a Value>, ()> {
    let mut left = BTreeMap::new();
    for row in rows {
        left.insert(remote_id(&row["id"]).ok_or(())?, row);
    }
    let mut result = vec![];
    while !left.is_empty() {
        let ready = left
            .iter()
            .filter(|(_, v)| remote_id(&v[parent]).is_none_or(|p| !left.contains_key(&p)))
            .map(|(k, _)| k.clone())
            .collect::<Vec<_>>();
        if ready.is_empty() {
            return Err(());
        }
        for k in ready {
            result.push(left.remove(&k).ok_or(())?)
        }
    }
    Ok(result)
}
fn instant(v: &Value) -> Option<DateTime<Utc>> {
    let s = text(v)?;
    s.parse().ok().or_else(|| format!("{s}Z").parse().ok())
}
fn take(local: &Value, raw: &Value, incoming: &Value) -> bool {
    if local["remote"].is_null() {
        return true;
    }
    if !local["deleted_at"].is_null() || local["before"] == *incoming {
        return false;
    }
    let remote = instant(&raw["updated_at"]);
    if remote.is_some() && remote == instant(&local["at"]) {
        return false;
    }
    local["linked"] == local["version"]
        || remote.is_none()
        || remote >= instant(&local["updated_at"])
}
fn lookup(map: &HashMap<(&str, String), String>, k: &str, key: &Value) -> Result<Value, ()> {
    if key.is_null() {
        return Ok(Value::Null);
    }
    Ok(json!(map.get(&(k, remote_id(key).ok_or(())?)).ok_or(())?))
}
/// Whether this is the new item of an old batch whose answer never came.
fn arrived(kind: &str, write: &Value, incoming: &Value, ids: &HashMap<String, String>) -> bool {
    let mut sent = write["remoteState"].clone();
    push::resolve(&mut sent, &["projectId"], ids);
    let name = if kind == "task" { "content" } else { "name" };
    text(&sent[name]).map(str::trim) == text(&incoming[name])
        && sent["projectId"] == incoming["projectId"]
}
/// Whether Todoist's version replaces a change that it never had.
fn lost(
    kind: &str,
    local: &Value,
    before: &Value,
    incoming: &Value,
    refs: &HashMap<String, String>,
) -> bool {
    let Ok(Value::Object(now)) = state::local(kind, local, refs) else {
        return false;
    };
    now.iter()
        .any(|(k, v)| *v != before[k] && *v != incoming[k])
}
/// `old` is a batch that may not be sent again: see `flush`. It tells which
/// unknown items of Todoist are the ones it created, and which repeating tasks it
/// already completed.
fn plan(rows: &[Value], data: &Value, old: &Value) -> Result<Vec<Value>, ()> {
    let writes = array(&old["writes"])
        .iter()
        .filter(|w| !array(&w["requires"]).is_empty())
        .filter_map(|w| Some(((text(&w["kind"])?, text(&w["localId"])?), w)))
        .collect::<HashMap<_, _>>();
    let closed = array(&old["commands"])
        .iter()
        .filter(|cmd| cmd["type"] == "item_close")
        .filter_map(|cmd| remote_id(&cmd["args"]["id"]))
        .collect::<HashSet<_>>();
    let mut ids = HashMap::new();
    let mut refs = HashMap::new();
    let mut links = HashMap::new();
    let mut locals = HashMap::new();
    for row in rows {
        let k = text(&row["kind"]).ok_or(())?;
        let key = text(&row["id"]).ok_or(())?;
        locals.insert(key, row);
        if let Some(r) = remote_id(&row["remote"]) {
            refs.insert(key.to_owned(), r.clone());
            links.insert((k, r), key.to_owned());
        }
    }
    let mut edits = vec![];
    let mut deletes = vec![];
    let mut claimed = HashSet::new();
    for (kind, list) in KINDS
        .into_iter()
        .zip(["projects", "labels", "filters", "sections", "items"])
    {
        let mut present = HashSet::new();
        for raw in ordered(array(&data[list]), "parent_id")? {
            let remote = remote_id(&raw["id"]).ok_or(())?;
            present.insert(remote.clone());
            let key = (kind, remote.clone());
            let current = links
                .get(&key)
                .and_then(|local| locals.get(local.as_str()).copied());
            if raw["is_deleted"] == true {
                if let Some(v) = current
                    && v["is_inbox"] != true
                {
                    let write = writes.get(&(kind, text(&v["id"]).unwrap_or_default()));
                    let lost = write.is_some_and(|w| w["drop"] != true);
                    deletes.push(json!({"action":"remove","kind":kind,"id":v["id"],"remote":remote,"version":v["version"],"lost":lost}));
                }
                continue;
            }
            let incoming = state::remote(kind, raw)?;
            let local = current
                .or_else(|| {
                    rows.iter().find(|v| {
                        v["kind"] == kind
                            && v["remote"].is_null()
                            && v["deleted_at"].is_null()
                            && !claimed.contains(text(&v["id"]).unwrap_or_default())
                            && match kind {
                                "project" if raw["inbox_project"] == true => v["is_inbox"] == true,
                                "label" | "filter" => {
                                    text(&v["name"]).map(str::to_lowercase)
                                        == text(&incoming["name"]).map(str::to_lowercase)
                                }
                                _ => writes
                                    .get(&(kind, text(&v["id"]).unwrap_or_default()))
                                    .is_some_and(|w| arrived(kind, w, &incoming, &ids)),
                            }
                    })
                })
                .unwrap_or(&Value::Null);
            let lid = text(&local["id"])
                .map(str::to_owned)
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            claimed.insert(lid.clone());
            links.insert(key, lid.clone());
            let mut lose = false;
            if let Some(write) = writes.get(&(kind, lid.as_str())) {
                let mut linked = local.clone();
                let mut before = local["before"].clone();
                let create = local["remote"].is_null();
                if create {
                    linked["remote"] = json!(remote);
                    before = write["remoteState"].clone();
                    push::resolve(&mut before, &["projectId", "sectionId", "parentId"], &ids);
                    ids.insert(
                        text(&write["remoteRef"]).ok_or(())?.to_owned(),
                        remote.clone(),
                    );
                    refs.insert(lid.clone(), remote.clone());
                }
                // The completion of the batch, or the same one made in Todoist. A later
                // completion here is another one.
                let done = closed.contains(&remote)
                    && local["deleted_at"].is_null()
                    && local["waiting"] == write["syncedAt"]
                    && before["due"] != incoming["due"];
                if done {
                    if let Ok(now) = state::local(kind, local, &refs) {
                        before["due"] = now["due"].clone();
                    }
                } else if !take(&linked, raw, &incoming) {
                    if create {
                        // Changed here since. The push sends only the difference.
                        edits.push(json!({"kind":kind,"id":lid,"action":"ack","remote":remote,"state":incoming,
 "version":0,"at":instant(&raw["updated_at"]),"syncedAt":write["syncedAt"]}));
                    }
                    continue;
                }
                lose = lost(kind, local, &before, &incoming, &refs);
            } else if !take(local, raw, &incoming) {
                continue;
            }
            let project = lookup(&links, "project", &incoming["projectId"])?;
            let parent = lookup(&links, kind, &incoming["parentId"])?;
            let section = lookup(&links, "section", &incoming["sectionId"])?;
            edits.push(json!({"kind":kind,"id":lid,"action":"save","remote":remote,"state":incoming,"raw":raw,
 "version":local["version"],"at":instant(&raw["updated_at"]),"project":project,"parent":parent,"section":section,"lost":lose}));
        }
        if kind == "filter" && data["full_sync"] == true && data[list].is_array() {
            for row in rows.iter().filter(|r| {
                r["kind"] == "filter" && text(&r["remote"]).is_some_and(|k| !present.contains(k))
            }) {
                deletes.push(json!({"kind":"filter","id":row["id"],"remote":row["remote"],"action":"remove","version":row["version"]}))
            }
        }
    }
    edits.extend(deletes.into_iter().rev());
    Ok(edits)
}
fn checkpoint(cursor: &Value, data: &Value) -> Result<Value, ()> {
    let mut next = cursor.clone();
    if let Some(next) = next.as_object_mut() {
        next.remove("pendingPush");
    }
    next["syncToken"] = json!(text(&data["sync_token"]).ok_or(())?);
    if data["full_sync"] == true {
        for (k, flag) in [
            ("notes", "notesSynced"),
            ("filters", "filtersSynced"),
            ("view_options", "viewOptionsSynced"),
        ] {
            if data[k].is_array() {
                next[flag] = json!(true)
            }
        }
    }
    if let Some(map) = data["user_plan_limits"]["current"].as_object() {
        let mut limits = json!({});
        for (field, key) in [
            ("active_projects", "activeProjects"),
            ("sections_per_project", "sectionsPerProject"),
            ("tasks_per_project", "tasksPerProject"),
            ("labels_per_task", "labelsPerTask"),
            ("activity_log_limit", "activityLogDays"),
        ] {
            if let Some(n) = map.get(field).and_then(Value::as_u64).filter(|n| *n > 0) {
                limits[key] = json!(n)
            }
        }
        next["planLimits"] = limits;
    }
    Ok(next)
}
impl Run<'_> {
    pub(super) async fn pull(&mut self) -> Result<(), ()> {
        let complete = ["notesSynced", "filtersSynced", "viewOptionsSynced"]
            .iter()
            .all(|k| self.cursor[k] == true);
        let token = if complete {
            text(&self.cursor["syncToken"]).unwrap_or("*")
        } else {
            "*"
        };
        let mut data = self.read(token).await?;
        for round in 0..2 {
            if let Some(items) = data["items"].as_array_mut() {
                for raw in items {
                    // Never trust a synthetic local field from a provider response.
                    if let Some(v) = raw.as_object_mut() {
                        v.remove("wallZone");
                    }
                    if let Some(s) = text(&raw["due"]["date"]).filter(|v| v.ends_with('Z')) {
                        let (wall,zone)=sqlx::query_as::<_,(String,String)>("SELECT to_char($1::timestamptz AT TIME ZONE zone,'YYYY-MM-DD\"T\"HH24:MI:SS'),zone FROM (SELECT coalesce((SELECT name FROM pg_timezone_names WHERE name=$2),'UTC') AS zone) z")
 .bind(s).bind(text(&raw["due"]["timezone"])).fetch_one(self.db).await.map_err(|_|())?;
                        raw["due"]["date"] = json!(wall);
                        raw["wallZone"] = json!(zone);
                    }
                }
            }
            let mut tx = self.db.begin().await.map_err(|_| ())?;
            let rows = self.step(&mut tx, "snapshot", json!({})).await?;
            let edits = match plan(array(&rows), &data, &self.cursor["pendingPush"]) {
                Ok(edits) => edits,
                Err(()) if round == 0 && data["full_sync"] != true => {
                    tx.rollback().await.map_err(|_| ())?;
                    data = self.read("*").await?;
                    continue;
                }
                _ => return Err(()),
            };
            let cursor = checkpoint(&self.cursor, &data)?;
            self.step(
                &mut tx,
                "apply",
                json!({"changes":edits,"bump":!edits.is_empty()}),
            )
            .await?;
            if self.extras(&mut tx, &data).await? && edits.is_empty() {
                self.step(&mut tx, "apply", json!({"changes":[],"bump":true}))
                    .await?;
            }
            self.step(&mut tx,"checkpoint",json!({"previous":self.cursor["pendingPush"],"cursor":cursor,"full":data["full_sync"]==true})).await?;
            tx.commit().await.map_err(|_| ())?;
            self.cursor = cursor;
            for edit in edits {
                let index = KINDS.iter().position(|k| edit["kind"] == *k).ok_or(())?;
                if edit["lost"] == true {
                    self.failed += 1;
                    self.counts[index][4] += 1;
                }
                if edit["action"] == "ack" {
                    continue;
                }
                let col = if edit["action"] == "remove" {
                    2
                } else {
                    usize::from(!edit["version"].is_null())
                };
                self.counts[index][col] += 1;
            }
            return Ok(());
        }
        Err(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orders_parents_and_rejects_cycles() {
        let rows = json!({"projects":[{"id":"p"}],"items":[{"id":"a","parent_id":"b","project_id":"p"},{"id":"b","project_id":"p"}]});
        let changes = plan(&[], &rows, &Value::Null).unwrap();
        assert_eq!(changes[2]["parent"], changes[1]["id"]);
        assert!(
            ordered(
                &[json!({"id":1,"parent_id":2}), json!({"id":2,"parent_id":1})],
                "parent_id"
            )
            .is_err()
        )
    }
    #[test]
    fn keep_local_changes_on_echo() {
        let local = json!({"remote":"t","version":2,"linked":1,"before":{"content":"old"},"updated_at":"2026-12-01T00:00:00"});
        assert!(!take(&local, &json!({}), &local["before"]));
        assert!(!take(
            &local,
            &json!({"updated_at":"2026-10-01T12:00:00Z"}),
            &json!({})
        ));
        assert!(take(
            &local,
            &json!({"updated_at":"2026-12-01T12:00:00Z"}),
            &json!({})
        ));
    }
    /// An old batch with one change of each kind, and what Todoist has by now.
    fn old() -> (Vec<Value>, Value) {
        let due = |day: &str| json!({"date":day,"time":null,"repeat":"every day"});
        let task = |content: &str| {
            json!({"content":content,"description":"","projectId":"p","sectionId":null,
 "parentId":null,"priority":1,"labels":[],"due":null,"deadline":null,"duration":null,"checked":false,"childOrder":0})
        };
        let row = |id: &str, content: &str| {
            json!({"kind":"task","id":id,"version":2,"content":content,"description":"","project_id":"home",
 "priority":1,"labels":[],"checked":false,"child_order":0,"updated_at":"2026-12-01T12:00:00"})
        };
        let mut edited = row("edited", "Here");
        edited["remote"] = json!("1");
        edited["linked"] = json!(1);
        edited["before"] = task("Before");
        let mut daily = row("daily", "Daily");
        daily["remote"] = json!("2");
        daily["linked"] = json!(1);
        daily["before"] = task("Daily");
        daily["before"]["due"] = due("2026-12-01");
        daily["due_date"] = json!("2026-12-02");
        daily["due_string"] = json!("every day");
        daily["due_is_recurring"] = json!(true);
        daily["waiting"] = json!("2026-12-01T12:00:00+00:00");
        let project =
            json!({"kind":"project","id":"home","version":1,"linked":1,"remote":"p","name":"Home"});
        let rows = vec![project, edited, daily, row("new", "New")];
        let write = |id: &str, reference: &str, state: Value| {
            json!({"kind":"task","localId":id,"remoteRef":reference,"localVersion":2,"remoteState":state,
 "requires":["u"],"drop":false,"syncedAt":"2026-12-01T12:00:00+00:00"})
        };
        let batch = json!({"commands":[{"type":"item_close","args":{"id":"2"}}],"writes":[
            write("edited", "1", task("Here")), write("daily", "2", task("Daily")), write("new", "temp", task("New"))]});
        (rows, batch)
    }
    fn item(id: &str, content: &str, at: &str) -> Value {
        json!({"id":id,"content":content,"project_id":"p","updated_at":at})
    }
    fn read(rows: &[Value], batch: &Value, item: Value) -> Vec<Value> {
        plan(rows, &json!({"items":[item]}), batch).unwrap()
    }
    #[test]
    fn an_old_batch_knows_the_items_it_created() {
        let (mut rows, batch) = old();
        let sent = item("3", "New", "2026-12-01T12:00:05Z");
        let edits = read(&rows, &batch, sent.clone());
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0]["id"], "new");
        assert_eq!(edits[0]["action"], "save");
        assert_eq!(edits[0]["lost"], false);

        // A change since then stays, and the push sends the difference.
        rows[3]["content"] = json!("New and changed");
        rows[3]["version"] = json!(3);
        rows[3]["updated_at"] = json!("2026-12-10T12:00:00");
        let edits = read(&rows, &batch, sent);
        assert_eq!(edits[0]["id"], "new");
        assert_eq!(edits[0]["action"], "ack");
        assert_eq!(edits[0]["version"], 0);

        // Another item, or the same words without an old batch.
        let other = item("4", "Another", "2026-12-01T12:00:05Z");
        assert_ne!(read(&rows, &batch, other)[0]["id"], "new");
        let same = item("3", "New and changed", "2026-12-01T12:00:05Z");
        assert_ne!(read(&rows, &Value::Null, same)[0]["id"], "new");
    }
    #[test]
    fn an_old_change_gives_way_only_to_a_later_one() {
        let (rows, batch) = old();
        let earlier = item("1", "There", "2026-11-30T12:00:00Z");
        assert!(read(&rows, &batch, earlier).is_empty());
        let later = item("1", "There", "2026-12-05T12:00:00Z");
        let edits = read(&rows, &batch, later);
        assert_eq!(edits[0]["action"], "save");
        assert_eq!(edits[0]["lost"], true);
        // It arrived, only the answer did not.
        let arrived = item("1", "Here", "2026-12-01T12:00:05Z");
        assert_eq!(read(&rows, &batch, arrived)[0]["lost"], false);
        let gone = json!({"id":"1","is_deleted":true});
        let edits = read(&rows, &batch, gone);
        assert_eq!(edits[0]["action"], "remove");
        assert_eq!(edits[0]["lost"], true);
    }
    #[test]
    fn an_old_completion_of_a_repeating_task_counts_once() {
        let (mut rows, batch) = old();
        let daily = |day: &str| {
            let mut daily = item("2", "Daily", "2026-12-01T12:00:05Z");
            daily["due"] = json!({"date":day,"string":"every day","is_recurring":true});
            daily
        };
        // Changed here since, so Todoist's version is not the later one.
        rows[2]["updated_at"] = json!("2026-12-10T12:00:00");
        assert!(read(&rows, &batch, daily("2026-12-01")).is_empty());
        let edits = read(&rows, &batch, daily("2026-12-03"));
        assert_eq!(edits[0]["action"], "save");
        assert_eq!(edits[0]["lost"], false);
        // Completed here once more: that one still has to be sent.
        rows[2]["waiting"] = json!("2026-12-10T12:00:00+00:00");
        assert!(read(&rows, &batch, daily("2026-12-03")).is_empty());
    }
}
