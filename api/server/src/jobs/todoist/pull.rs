use super::*;
use chrono::{DateTime, Utc};
use kamille_platform::zones;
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
fn plan(rows: &[Value], data: &Value) -> Result<Vec<Value>, ()> {
    let mut links = HashMap::new();
    let mut locals = HashMap::new();
    for row in rows {
        let k = text(&row["kind"]).ok_or(())?;
        let key = text(&row["id"]).ok_or(())?;
        locals.insert(key, row);
        if let Some(r) = remote_id(&row["remote"]) {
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
                    deletes.push(json!({"action":"remove","kind":kind,"id":v["id"],"remote":remote,"version":v["version"]}));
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
                                "project" => raw["inbox_project"] == true && v["is_inbox"] == true,
                                "label" | "filter" => {
                                    text(&v["name"]).map(str::to_lowercase)
                                        == text(&incoming["name"]).map(str::to_lowercase)
                                }
                                _ => false,
                            }
                    })
                })
                .unwrap_or(&Value::Null);
            let lid = text(&local["id"])
                .map(str::to_owned)
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            claimed.insert(lid.clone());
            links.insert(key, lid.clone());
            if !take(local, raw, &incoming) {
                continue;
            }
            let project = lookup(&links, "project", &incoming["projectId"])?;
            let parent = lookup(&links, kind, &incoming["parentId"])?;
            let section = lookup(&links, "section", &incoming["sectionId"])?;
            edits.push(json!({"kind":kind,"id":lid,"action":"save","remote":remote,"state":incoming,"raw":raw,
 "version":local["version"],"at":instant(&raw["updated_at"]),"project":project,"parent":parent,"section":section}));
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
                        let zone = match text(&raw["due"]["timezone"]) {
                            Some(zone) => zones::zone_name(self.db, zone).await.map_err(|_| ())?,
                            None => None,
                        };
                        let zone = zone.unwrap_or_else(|| "UTC".into());
                        let wall = sqlx::query_scalar::<_, String>(
                            "SELECT to_char($1::timestamptz AT TIME ZONE $2,'YYYY-MM-DD\"T\"HH24:MI:SS')",
                        )
                        .bind(s)
                        .bind(&zone)
                        .fetch_one(self.db)
                        .await
                        .map_err(|_| ())?;
                        raw["due"]["date"] = json!(wall);
                        raw["wallZone"] = json!(zone);
                    }
                }
            }
            let mut tx = self.db.begin().await.map_err(|_| ())?;
            let rows = self.step(&mut tx, "snapshot", json!({})).await?;
            let edits = match plan(array(&rows), &data) {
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
        let changes = plan(&[], &rows).unwrap();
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
}
