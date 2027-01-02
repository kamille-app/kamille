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
pub(super) fn instant(v: &Value) -> Option<DateTime<Utc>> {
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
/// Where an item belongs here.
#[derive(Clone, Default)]
struct Place {
    project: Option<String>,
    section: Option<String>,
    parent: Option<String>,
}
type Key = (&'static str, String);
struct Plan<'a> {
    data: &'a Value,
    /// The items here before the pull, and where each is during it.
    rows: HashMap<&'a str, &'a Value>,
    places: HashMap<String, Place>,
    /// The id here of an item of Todoist, and the other way round. One that
    /// Todoist does not have goes by its own.
    links: HashMap<Key, String>,
    refs: HashMap<String, String>,
    /// What was deleted here, or would go with that, and has to stay. `missing` is
    /// what this attempt found in addition.
    back: &'a HashSet<Key>,
    missing: HashSet<Key>,
    /// Unknown items that go with what was deleted here, and when that was.
    left: HashMap<Key, Option<DateTime<Utc>>>,
    edits: Vec<Value>,
}
fn list(kind: &str) -> &'static str {
    match kind {
        "project" => "projects",
        "section" => "sections",
        "label" => "labels",
        "filter" => "filters",
        _ => "items",
    }
}
impl<'a> Plan<'a> {
    fn new(rows: &'a [Value], data: &'a Value, back: &'a HashSet<Key>) -> Result<Self, ()> {
        let mut plan = Self {
            data,
            rows: HashMap::new(),
            places: HashMap::new(),
            links: HashMap::new(),
            refs: HashMap::new(),
            back,
            missing: HashSet::new(),
            left: HashMap::new(),
            edits: vec![],
        };
        for row in rows {
            let kind = text(&row["kind"]).ok_or(())?;
            let kind = KINDS.into_iter().find(|k| *k == kind).ok_or(())?;
            let key = text(&row["id"]).ok_or(())?;
            plan.rows.insert(key, row);
            let id = |k: &str| text(&row[k]).map(str::to_owned);
            let place = Place {
                project: id("project_id"),
                section: id("section_id"),
                parent: id(if kind == "project" {
                    "parent_project_id"
                } else {
                    "parent_task_id"
                }),
            };
            plan.places.insert(key.to_owned(), place);
            let remote = remote_id(&row["remote"]);
            plan.refs.insert(
                key.to_owned(),
                remote.clone().unwrap_or_else(|| key.to_owned()),
            );
            if let Some(remote) = remote {
                plan.links.insert((kind, remote), key.to_owned());
            }
        }
        Ok(plan)
    }
    fn link(&mut self, kind: &'static str, remote: &str, id: &str) {
        self.links.insert((kind, remote.to_owned()), id.to_owned());
        self.refs.insert(id.to_owned(), remote.to_owned());
    }
    fn deleted(&self, id: &str) -> Option<&'a Value> {
        let row = self.rows.get(id)?;
        (!row["deleted_at"].is_null()).then_some(*row)
    }
    /// The items that this one belongs to at Todoist.
    fn belongs(kind: &'static str, incoming: &Value) -> [Option<Key>; 3] {
        [
            ("project", "projectId"),
            ("section", "sectionId"),
            (kind, "parentId"),
        ]
        .map(|(kind, field)| Some((kind, remote_id(&incoming[field])?)))
    }
    /// Todoist's place, or the time of the last deletion here that takes it away.
    /// What was added or changed after that stays, and with `force` everything.
    /// Then the next attempt has to keep the place.
    fn place(
        &mut self,
        kind: &'static str,
        raw: &Value,
        incoming: &Value,
        force: bool,
    ) -> Result<Result<Place, Option<DateTime<Utc>>>, ()> {
        let belongs = Self::belongs(kind, incoming);
        let mut gone = HashMap::new();
        for key in belongs.iter().flatten() {
            if let Some(at) = self.left.get(key) {
                gone.insert(key.clone(), *at);
            } else if let Some(row) = self.deleted(self.links.get(key).ok_or(())?) {
                gone.insert(key.clone(), instant(&row["deleted_at"]));
            }
        }
        if !gone.is_empty() {
            let time = instant(&raw["updated_at"]).or_else(|| instant(&raw["added_at"]));
            let last = gone.values().max().copied().flatten();
            if force || time.is_none() || time > last {
                self.missing.extend(gone.into_keys());
            }
            return Ok(Err(last));
        }
        let [project, section, parent] = belongs.map(|key| key.map(|key| self.links[&key].clone()));
        Ok(Ok(Place {
            project,
            section,
            parent,
        }))
    }
    /// Whether this is in something at Todoist that was deleted here.
    fn leaves(&self, kind: &'static str, incoming: &Value) -> bool {
        Self::belongs(kind, incoming).iter().flatten().any(|key| {
            let deleted = |id: &String| self.deleted(id).is_some();
            self.back.contains(key)
                || self.left.contains_key(key)
                || self.links.get(key).is_some_and(deleted)
        })
    }
    /// A change here may have moved what the item belongs to. It goes along,
    /// because a section and a parent are always in the same project.
    fn fit(&self, kind: &str, id: &str, mut place: Place) -> Place {
        let mut above = place.parent.clone();
        for _ in 0..self.places.len() {
            let Some(next) = above else { break };
            if next == id {
                place.parent = None;
                break;
            }
            above = self.places.get(&next).and_then(|p| p.parent.clone());
        }
        if kind != "task" {
            return place;
        }
        let home = |id: &Option<String>| self.places.get(id.as_deref()?);
        if let Some(parent) = home(&place.parent)
            && parent.project != place.project
        {
            place.project = parent.project.clone();
            place.section = parent.section.clone();
        }
        if let Some(section) = home(&place.section)
            && section.project != place.project
        {
            if place.parent.is_none() {
                place.project = section.project.clone();
            } else {
                place.section = None;
            }
        }
        place
    }
    #[expect(clippy::too_many_arguments)]
    fn save(
        &mut self,
        kind: &'static str,
        id: &str,
        remote: &str,
        state: &Value,
        raw: &Value,
        version: &Value,
        place: Place,
        lost: bool,
    ) {
        let place = self.fit(kind, id, place);
        self.edits.push(json!({"kind":kind,"id":id,"action":"save","remote":remote,"state":state,"raw":raw,
 "version":version,"at":instant(&raw["updated_at"]),"project":place.project,"parent":place.parent,"section":place.section,"lost":lost}));
        self.places.insert(id.to_owned(), place);
    }
    /// Keep an item that was deleted here. It comes back as a new one, because the
    /// deleted one stays deleted.
    fn restore(&mut self, key: &Key, row: &Value, raw: &Value, incoming: &Value) -> Result<(), ()> {
        let (kind, remote) = key;
        // Only a full read has all that is in it.
        if self.data["full_sync"] != true {
            return Err(());
        }
        let Ok(place) = self.place(kind, raw, incoming, self.back.contains(key))? else {
            return Ok(());
        };
        self.edits.push(json!({"kind":kind,"id":row["id"],"action":"drop","remote":remote,"version":row["version"]}));
        let id = Uuid::new_v4().to_string();
        self.link(kind, remote, &id);
        self.save(kind, &id, remote, incoming, raw, &Value::Null, place, false);
        Ok(())
    }
}
/// What was deleted here stays when something in it was added or changed later at
/// Todoist. That can be far below, so this plans again until nothing is missing.
pub(super) fn plan(rows: &[Value], data: &Value, batch: &Value) -> Result<Vec<Value>, ()> {
    let mut back = HashSet::new();
    loop {
        let (edits, missing) = attempt(rows, data, batch, &back)?;
        if missing.is_subset(&back) {
            return Ok(edits);
        }
        if data["full_sync"] != true {
            return Err(());
        }
        back.extend(missing);
    }
}
fn attempt(
    rows: &[Value],
    data: &Value,
    batch: &Value,
    back: &HashSet<Key>,
) -> Result<(Vec<Value>, HashSet<Key>), ()> {
    let mut old = old::Old::new(batch);
    let mut plan = Plan::new(rows, data, back)?;
    let mut deletes = vec![];
    let mut claimed = HashSet::new();
    for kind in KINDS {
        let list = list(kind);
        let mut present = HashSet::new();
        for raw in ordered(array(&data[list]), "parent_id")? {
            let remote = remote_id(&raw["id"]).ok_or(())?;
            present.insert(remote.clone());
            let key = (kind, remote.clone());
            let current = plan
                .links
                .get(&key)
                .and_then(|local| plan.rows.get(local.as_str()).copied());
            if raw["is_deleted"] == true {
                if let Some(v) = current
                    && v["is_inbox"] != true
                {
                    let lost = v["deleted_at"].is_null() && old.write(kind, v).is_some();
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
                                _ => old.created(kind, v, &incoming),
                            }
                    })
                })
                .unwrap_or(&Value::Null);
            if !local["deleted_at"].is_null() {
                if back.contains(&key) || old.outlives(kind, local, raw, &incoming) {
                    plan.restore(&key, local, raw, &incoming)?;
                }
                continue;
            }
            let lid = text(&local["id"])
                .map(str::to_owned)
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            claimed.insert(lid.clone());
            plan.link(kind, &remote, &lid);
            let write = old.write(kind, local);
            // Todoist's version is what the next push compares with.
            let ack = |synced: &Value| {
                json!({"kind":kind,"id":lid,"action":"ack","remote":remote,"state":incoming,
 "version":0,"at":instant(&raw["updated_at"]),"syncedAt":synced})
            };
            // It is somewhere else here. The push takes it there, before what it is in
            // at Todoist is deleted. Nothing else of it is compared.
            let moved = || {
                let mut state = local["before"].clone();
                for key in old::PLACE.iter().filter(|key| incoming.get(key).is_some()) {
                    state[key] = incoming[key].clone();
                }
                (state != local["before"]).then(|| {
                    json!({"kind":kind,"id":lid,"action":"ack","remote":remote,"state":state,
 "version":0,"at":local["at"],"syncedAt":local["synced"]})
                })
            };
            let settled = if let Some(write) = write {
                old.linked(write, &remote);
                let now = state::local(kind, local, &plan.refs)?;
                Some(old.settle(write, local, now, raw, &incoming))
            } else if take(local, raw, &incoming) {
                None
            } else {
                if plan.leaves(kind, &incoming) {
                    plan.edits.extend(moved());
                }
                continue;
            };
            let rest = settled.as_ref().filter(|s| s.keeps);
            let rest = rest.map(|s| ack(&s.synced));
            if let Some(settled) = &settled
                && settled.keeps
                && !settled.takes
            {
                plan.edits.extend(rest);
                continue;
            }
            let stays = settled.as_ref().is_some_and(|s| s.stays);
            let place = if stays {
                Ok(plan.places[&lid].clone())
            } else {
                plan.place(
                    kind,
                    raw,
                    &incoming,
                    !local.is_null() || back.contains(&key),
                )?
            };
            let place = match place {
                Ok(place) => place,
                Err(at) if local.is_null() => {
                    plan.left.insert(key, at);
                    continue;
                }
                Err(_) => {
                    plan.edits.extend(moved());
                    continue;
                }
            };
            let mut raw = raw.clone();
            let (state, lost) = match &settled {
                Some(settled) => (&settled.state, settled.lost),
                None => (&incoming, false),
            };
            // The words of the fields that stay.
            if state["due"] != incoming["due"] {
                raw["due"] = json!({"string":local["due_string"],"lang":local["due_lang"]});
                raw["wallZone"] = local["due_timezone"].clone();
            }
            if state["deadline"] != incoming["deadline"] {
                raw["deadline"] = json!({"lang":local["deadline_lang"]});
            }
            plan.save(
                kind,
                &lid,
                &remote,
                state,
                &raw,
                &local["version"],
                place,
                lost,
            );
            plan.edits.extend(rest);
        }
        if kind == "filter" && data["full_sync"] == true && data[list].is_array() {
            for row in rows.iter().filter(|r| {
                r["kind"] == "filter" && text(&r["remote"]).is_some_and(|k| !present.contains(k))
            }) {
                deletes.push(json!({"kind":"filter","id":row["id"],"remote":row["remote"],"action":"remove","version":row["version"]}))
            }
        }
    }
    plan.edits.extend(deletes.into_iter().rev());
    Ok((plan.edits, plan.missing))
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
/// A full read does not have to show what was completed or deleted. The read before
/// it did. Going on from that one also reads again what changed between the two.
pub(super) fn add_missing(full: &mut Value, first: &Value) {
    let name = |raw: &Value| json!([remote_id(&raw["id"]), raw["view_type"], raw["object_id"]]);
    full["sync_token"] = first["sync_token"].clone();
    for list in KINDS.map(list).into_iter().chain(["notes", "view_options"]) {
        let Some(all) = full.get_mut(list).and_then(Value::as_array_mut) else {
            continue;
        };
        let known = all.iter().map(name).collect::<HashSet<_>>();
        let more = array(&first[list]).iter().cloned();
        all.extend(more.filter(|raw| !known.contains(&name(raw))));
    }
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
        let mut first = (data["full_sync"] != true).then(|| data.clone());
        let mut full = None;
        for round in 0..3 {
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
            let edits = match plan(array(&rows), &data, &self.cursor["pendingPush"]) {
                Ok(edits) => edits,
                Err(()) if round == 0 && data["full_sync"] != true => {
                    tx.rollback().await.map_err(|_| ())?;
                    data = self.read("*").await?;
                    if let Some(first) = first.take() {
                        full = Some(data.clone());
                        add_missing(&mut data, &first);
                    }
                    continue;
                }
                // What was added may belong to something that is not shown either.
                Err(()) if let Some(full) = full.take() => {
                    tx.rollback().await.map_err(|_| ())?;
                    data = full;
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
                if matches!(text(&edit["action"]), Some("ack" | "drop")) {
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
}
