//! The outbound journal is committed before calling Todoist. An ambiguous
//! response leaves the exact commands, including UUIDs and temp IDs, intact.
use super::*;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};

fn due(row: &Value, previous: &Value) -> Value {
    let Some(date) = text(&row["due_date"]) else {
        return Value::Null;
    };
    let lang = text(&row["due_lang"]).unwrap_or("en");
    let when = text(&row["due_time"])
        .map(|t| format!("{date}T{t}"))
        .unwrap_or_else(|| date.to_owned());
    if row["due_is_recurring"] == true
        && let Some(rule) = text(&row["due_string"])
    {
        if previous["repeat"] == rule.trim().to_lowercase() {
            return json!({"date":when,"string":rule,"lang":lang,"is_recurring":true});
        }
        return json!({"string":rule,"lang":lang});
    }
    if let Some(fixed) = text(&row["instant"]) {
        return json!({"date":fixed,"timezone":row["due_timezone"],"lang":lang});
    }
    json!({"date":when,"lang":lang})
}
fn commands(row: &Value, state: &Value, reference: &str, rows: &[Value]) -> Result<Vec<Value>, ()> {
    let kind = text(&row["kind"]).ok_or(())?;
    let noun = if kind == "task" { "item" } else { kind };
    let create = row["remote"].is_null();
    let before = &row["before"];
    let mut cmds = vec![];
    let mut emit = |op: &str, args: Value| {
        let mut cmd = json!({"uuid":Uuid::new_v4(),"type":format!("{noun}_{op}"),"args":args});
        if op == "add" {
            cmd["temp_id"] = json!(reference)
        }
        cmds.push(cmd)
    };
    if row["is_inbox"] == true {
        return Ok(cmds);
    }
    if !row["deleted_at"].is_null() {
        emit("delete", json!({"id":reference}));
        return Ok(cmds);
    }
    let changed = |k: &str| state.get(k).is_some() && (create || before[k] != state[k]);
    let mut args = json!({});
    for (field, key) in [
        ("name", "name"),
        ("content", "content"),
        ("description", "description"),
        ("color", "color"),
        ("isFavorite", "is_favorite"),
        ("viewStyle", "view_style"),
        ("isCollapsed", "is_collapsed"),
        ("query", "query"),
        ("priority", "priority"),
        ("labels", "labels"),
        ("duration", "duration"),
    ] {
        if changed(field) && !(create && (state[field].is_null() || field == "isCollapsed")) {
            args[key] = state[field].clone()
        }
    }
    let closing =
        kind == "task" && !create && !row["waiting"].is_null() && row["linked"] != row["version"];
    if !closing && changed("due") && (!create || !state["due"].is_null()) {
        args["due"] = due(row, &before["due"])
    }
    if changed("deadline") && (!create || !state["deadline"].is_null()) {
        args["deadline"] = text(&state["deadline"]).map_or(
            Value::Null,
            |date| json!({"date":date,"lang":text(&row["deadline_lang"]).unwrap_or("en")}),
        );
    }
    if create {
        for (field, key) in [
            ("parentId", "parent_id"),
            ("projectId", "project_id"),
            ("sectionId", "section_id"),
            ("childOrder", "child_order"),
        ] {
            if !state[field].is_null() {
                args[key] = state[field].clone()
            }
        }
        if kind == "filter" {
            args["item_order"] = row["item_order"].clone()
        }
        emit("add", args)
    } else {
        if args != json!({}) {
            args["id"] = json!(reference);
            emit("update", args)
        }
        if before.is_object() {
            if kind == "project" && changed("parentId") {
                emit(
                    "move",
                    json!({"id":reference,"parent_id":state["parentId"]}),
                )
            }
            if kind == "section" && changed("projectId") {
                emit(
                    "move",
                    json!({"id":reference,"project_id":state["projectId"]}),
                )
            }
            if kind == "task" {
                if changed("projectId") || changed("sectionId") || changed("parentId") {
                    let mut target = json!({"id":reference});
                    for (field, key) in [
                        ("parentId", "parent_id"),
                        ("sectionId", "section_id"),
                        ("projectId", "project_id"),
                    ] {
                        if !state[field].is_null() {
                            target[key] = state[field].clone();
                            break;
                        }
                    }
                    emit("move", target)
                }
                if before.get("childOrder").is_some()
                    && changed("childOrder")
                    && state["checked"] != true
                {
                    let items = rows
                        .iter()
                        .filter(|v| {
                            v["kind"] == "task"
                                && v["deleted_at"].is_null()
                                && v["checked"] == false
                                && !v["remote"].is_null()
                                && ["project_id", "parent_task_id", "section_id"]
                                    .iter()
                                    .all(|k| v[k] == row[k])
                        })
                        .map(|v| json!({"id":v["remote"],"child_order":v["child_order"]}))
                        .collect::<Vec<_>>();
                    emit("reorder", json!({"items":items}))
                }
                if closing {
                    emit("close", json!({"id":reference}))
                } else if changed("checked") {
                    emit(
                        if state["checked"] == true {
                            "complete"
                        } else {
                            "uncomplete"
                        },
                        json!({"id":reference}),
                    )
                }
            }
        }
    }
    if changed("archived") && (!create || state["archived"] == true) {
        emit(
            if state["archived"] == true {
                "archive"
            } else {
                "unarchive"
            },
            json!({"id":reference}),
        )
    }
    Ok(cmds)
}

pub(super) fn plan(rows: &[Value], cursor: &Value, manual: bool) -> Result<Value, ()> {
    let planned = Utc::now().to_rfc3339();
    let mut refs = HashMap::new();
    for row in rows {
        if let Some(remote) = remote_id(&row["remote"]) {
            refs.insert(text(&row["id"]).ok_or(())?.to_owned(), remote);
        }
    }
    let mut writes = vec![];
    let mut all = vec![];
    let mut ordered = vec![];
    for kind in KINDS {
        let group = rows
            .iter()
            .filter(|r| r["kind"] == kind)
            .cloned()
            .collect::<Vec<_>>();
        let parent = if kind == "project" {
            "parent_project_id"
        } else {
            "parent_task_id"
        };
        ordered.extend(pull::ordered(&group, parent)?.into_iter().cloned());
    }
    let live = ordered.iter().filter(|v| v["deleted_at"].is_null());
    let gone = ordered.iter().rev().filter(|v| !v["deleted_at"].is_null());
    for row in live.chain(gone) {
        let kind = text(&row["kind"]).ok_or(())?;
        let local = text(&row["id"]).ok_or(())?;
        let create = row["remote"].is_null();
        let deleted = !row["deleted_at"].is_null();
        if row["linked"] == row["version"]
            || create && (deleted || row["checked"] == true || row["is_inbox"] == true)
        {
            continue;
        }
        let refusal = &cursor["refused"][format!("{kind}:{local}")];
        if !manual
            && refusal["version"] == row["version"]
            && refusal["times"].as_u64().unwrap_or(0) >= 3
        {
            continue;
        }
        let state = if deleted {
            Value::Null
        } else if let Ok(s) = state::local(kind, row, &refs) {
            s
        } else {
            continue;
        };
        let reference = remote_id(&row["remote"]).unwrap_or_else(|| Uuid::new_v4().to_string());
        let list = commands(row, &state, &reference, rows)?;
        if all.len() + list.len() > 100 {
            break;
        }
        let needs = list.iter().map(|cmd| &cmd["uuid"]).collect::<Vec<_>>();
        // A completion made during provider I/O belongs to the next push.
        let fence = text(&row["waiting"])
            .or_else(|| text(&row["synced"]))
            .unwrap_or(&planned);
        writes.push(json!({"syncedAt":fence,"kind":kind,"localId":local,"remoteRef":reference,"localVersion":row["version"],"version":row["version"],"remoteState":state,"requires":needs,"drop":deleted}));
        refs.insert(local.to_owned(), reference);
        all.extend(list);
    }
    Ok(json!({"commands":all,"writes":writes,"plannedAt":planned}))
}
pub(super) fn resolve(v: &mut Value, keys: &[&str], ids: &HashMap<String, String>) {
    for k in keys {
        if let Some(real) = text(&v[k]).and_then(|id| ids.get(id)) {
            v[k] = json!(real)
        }
    }
}
impl Run<'_> {
    pub(super) async fn flush(&mut self) -> Result<(), ()> {
        let pending = &self.cursor["pendingPush"];
        if pending.is_null() {
            return Ok(());
        }
        if pending["todoistId"] != self.grant["profile"] || !pending["writes"].is_array() {
            return Err(());
        }
        let planned = text(&pending["plannedAt"])
            .ok_or(())?
            .parse::<DateTime<Utc>>()
            .map_err(|_| ())?;
        // Todoist may no longer know the ids of these commands, so they are never
        // sent again. The pull compares the changes with what Todoist has and ends
        // the batch. The push then sends what is still missing, with new ids.
        if Utc::now() - planned > chrono::Duration::days(13) {
            return Ok(());
        }
        let mut ids = HashMap::new();
        let mut ok = HashSet::new();
        let mut temps = HashSet::new();
        let mut refused = HashSet::new();
        for group in pending["commands"].as_array().ok_or(())?.chunks(100) {
            let mut batch = group.to_vec();
            for cmd in &mut batch {
                resolve(
                    &mut cmd["args"],
                    &["id", "project_id", "section_id", "parent_id"],
                    &ids,
                );
                if let Some(temp) = remote_id(&cmd["temp_id"]) {
                    temps.insert(temp);
                }
            }
            let answer = self
                .request(&[("commands", json!(batch).to_string())])
                .await?;
            for cmd in group {
                let key = text(&cmd["uuid"]).ok_or(())?;
                let status = &answer["sync_status"][key];
                let gone = status["http_code"] == 404
                    && text(&cmd["type"]).is_some_and(|op| op.ends_with("_delete"));
                if status == "ok" || gone {
                    ok.insert(key);
                    if let Some(temp) = text(&cmd["temp_id"]) {
                        ids.insert(
                            temp.to_owned(),
                            remote_id(&answer["temp_id_mapping"][temp]).ok_or(())?,
                        );
                    }
                } else if status["error_code"] == 20
                    || matches!(
                        status["http_code"].as_u64(),
                        Some(400 | 403 | 404 | 413 | 422)
                    )
                {
                    refused.insert(key);
                } else {
                    return Err(());
                }
            }
        }
        let mut edits = vec![];
        let mut cursor = self.cursor.clone();
        cursor.as_object_mut().ok_or(())?.remove("pendingPush");
        if !cursor["refused"].is_object() {
            cursor["refused"] = json!({})
        }
        for write in array(&pending["writes"]) {
            let kind = text(&write["kind"]).ok_or(())?;
            let index = KINDS.iter().position(|k| *k == kind).ok_or(())?;
            let local = text(&write["localId"]).ok_or(())?;
            let key = format!("{kind}:{local}");
            let needs = write["requires"].as_array().ok_or(())?;
            let reference = text(&write["remoteRef"]).ok_or(())?;
            let actual = ids.get(reference).map(String::as_str).unwrap_or(reference);
            let mut state = write["remoteState"].clone();
            resolve(&mut state, &["projectId", "sectionId", "parentId"], &ids);
            if needs
                .iter()
                .any(|id| text(id).is_none_or(|s| !ok.contains(s)))
            {
                self.failed += 1;
                self.counts[index][4] += 1;
                if needs
                    .iter()
                    .any(|v| text(v).is_some_and(|s| refused.contains(s)))
                {
                    let prev = &cursor["refused"][&key];
                    let n = if prev["version"] == write["version"] {
                        prev["times"].as_u64().unwrap_or(0) + 1
                    } else {
                        1
                    };
                    cursor["refused"][&key] = json!({"version":write["version"],"times":n});
                }
                // A successful add must remain linked even if a following archive failed.
                if !ids.contains_key(reference) {
                    continue;
                }
                state["archived"] = json!(false);
                edits.push(json!({"kind":kind,"action":"ack","id":local,"remote":actual,"version":0,"state":state}));
                continue;
            }
            if temps.contains(reference) && !ids.contains_key(reference) {
                return Err(());
            }
            cursor["refused"].as_object_mut().ok_or(())?.remove(&key);
            edits.push(json!({"kind":kind,"action":if write["drop"]==true{"drop"}else{"ack"},"id":local,"remote":actual,"version":write["localVersion"],"syncedAt":write["syncedAt"],"state":state}));
            if !needs.is_empty() {
                self.counts[index][3] += 1;
            }
        }
        let mut tx = self.db.begin().await.map_err(|_| ())?;
        self.step(&mut tx, "apply", json!({"changes":edits}))
            .await?;
        self.step(
            &mut tx,
            "checkpoint",
            json!({"previous":pending,"cursor":cursor}),
        )
        .await?;
        tx.commit().await.map_err(|_| ())?;
        self.cursor = cursor;
        Ok(())
    }
    pub(super) async fn push(&mut self, manual: bool) -> Result<(), ()> {
        for _ in 0..20 {
            let mut tx = self.db.begin().await.map_err(|_| ())?;
            let rows = self.step(&mut tx, "snapshot", json!({})).await?;
            let mut pending = plan(array(&rows), &self.cursor, manual)?;
            if array(&pending["writes"]).is_empty() {
                return Ok(());
            }
            pending["todoistId"] = self.grant["profile"].clone();
            self.step(&mut tx, "pending", json!({"pending":pending}))
                .await?;
            tx.commit().await.map_err(|_| ())?;
            self.cursor["pendingPush"] = pending;
            let failed = self.failed;
            self.flush().await?;
            if self.failed > failed {
                break;
            }
        }
        Ok(())
    }
}

#[test]
fn add_dependencies_and_recovery() {
    let rows = json!([{"kind":"task","id":"t","version":1,"content":"test","project_id":"p","checked":false},{"kind":"project","name":"Work","id":"p","version":1}]);
    let batch = plan(array(&rows), &json!({}), false).unwrap();
    let list = array(&batch["commands"]);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["temp_id"], list[1]["args"]["project_id"]);
    assert_eq!(batch["writes"][1]["requires"][0], list[1]["uuid"]);
}
