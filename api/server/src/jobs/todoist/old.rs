//! A batch of changes that waited too long to be sent again: see `flush`. Nobody
//! knows whether it arrived. What Todoist has now is compared with it, one field
//! at a time, so that the later change wins and nothing is added or done twice.
use super::*;
use chrono::{DateTime, Utc};
use pull::instant;
use std::collections::{HashMap, HashSet};

/// Where an item belongs is one field. Its parts only make sense together.
pub(super) const PLACE: [&str; 3] = ["projectId", "sectionId", "parentId"];

fn field(state: &Value, key: &str) -> Value {
    if key == "place" {
        return json!(PLACE.map(|k| &state[k]));
    }
    state[key].clone()
}

pub(super) struct Old<'a> {
    exists: bool,
    planned: Option<DateTime<Utc>>,
    writes: HashMap<(&'a str, &'a str), &'a Value>,
    closed: HashSet<String>,
    /// What the batch calls an item that it creates, and what that is called now.
    ids: HashMap<String, String>,
}

/// What becomes of an item that the batch changed.
pub(super) struct Settled {
    /// The state here afterwards.
    pub(super) state: Value,
    /// Fields of this side stay and have to be sent.
    pub(super) keeps: bool,
    /// Fields of Todoist are saved here.
    pub(super) takes: bool,
    /// The item stays where it is here.
    pub(super) stays: bool,
    /// A change made here gives way and never reaches Todoist.
    pub(super) lost: bool,
    /// The last completion that Todoist has.
    pub(super) synced: Value,
}

impl<'a> Old<'a> {
    pub(super) fn new(batch: &'a Value) -> Self {
        // Only new items have a name that Todoist does not know.
        let names = array(&batch["commands"]).iter();
        let names = names.filter_map(|cmd| text(&cmd["temp_id"]));
        let names = names.collect::<HashSet<_>>();
        let mut ids = HashMap::new();
        let mut writes = HashMap::new();
        for write in array(&batch["writes"]) {
            let (Some(kind), Some(local)) = (text(&write["kind"]), text(&write["localId"])) else {
                continue;
            };
            if let Some(name) = text(&write["remoteRef"]).filter(|name| names.contains(name)) {
                ids.insert(name.to_owned(), local.to_owned());
            }
            if !array(&write["requires"]).is_empty() {
                writes.insert((kind, local), write);
            }
        }
        let closed = array(&batch["commands"])
            .iter()
            .filter(|cmd| cmd["type"] == "item_close")
            .filter_map(|cmd| remote_id(&cmd["args"]["id"]))
            .collect();
        Self {
            exists: batch.is_object(),
            planned: instant(&batch["plannedAt"]),
            writes,
            closed,
            ids,
        }
    }
    pub(super) fn write(&self, kind: &str, local: &Value) -> Option<&'a Value> {
        self.writes.get(&(kind, text(&local["id"])?)).copied()
    }
    /// This item has an id at Todoist now.
    pub(super) fn linked(&mut self, write: &Value, remote: &str) {
        if let Some(name) = text(&write["remoteRef"]) {
            self.ids.insert(name.to_owned(), remote.to_owned());
        }
    }
    fn sent(&self, write: &Value) -> Value {
        let mut state = write["remoteState"].clone();
        push::resolve(&mut state, &PLACE, &self.ids);
        state
    }
    /// Whether this unknown item of Todoist is the one that the batch created.
    pub(super) fn created(&self, kind: &str, local: &Value, incoming: &Value) -> bool {
        let Some(write) = self.write(kind, local) else {
            return false;
        };
        let sent = self.sent(write);
        let name = if kind == "task" { "content" } else { "name" };
        text(&sent[name]).map(str::trim) == text(&incoming[name])
            && field(&sent, "place") == field(incoming, "place")
    }
    /// Whether Todoist's version is a later change than the deletion here.
    pub(super) fn outlives(
        &self,
        kind: &str,
        local: &Value,
        raw: &Value,
        incoming: &Value,
    ) -> bool {
        let sent = self.write(kind, local).map(|write| self.sent(write));
        self.exists
            && instant(&raw["updated_at"]) > instant(&local["deleted_at"])
            && local["before"] != *incoming
            && sent.as_ref() != Some(incoming)
    }
    pub(super) fn settle(
        &self,
        write: &Value,
        local: &Value,
        now: Value,
        raw: &Value,
        incoming: &Value,
    ) -> Settled {
        let sent = self.sent(write);
        let create = local["remote"].is_null();
        let before = if create { &sent } else { &local["before"] };
        let remote = instant(&raw["updated_at"]);
        let untouched = *before == *incoming || remote.is_some() && remote == instant(&local["at"]);
        // The completion of the batch, or the same one made in Todoist.
        let closed = before["due"] != incoming["due"]
            && remote_id(&raw["id"]).is_some_and(|id| self.closed.contains(&id));
        let since = remote.is_none() || remote > self.planned;
        let mut settled = Settled {
            state: incoming.clone(),
            keeps: false,
            takes: false,
            stays: false,
            lost: false,
            synced: if create || closed {
                write["syncedAt"].clone()
            } else {
                local["synced"].clone()
            },
        };
        let keys = now.as_object().into_iter().flat_map(|now| now.keys());
        let keys = keys.map(String::as_str).filter(|k| !PLACE.contains(k));
        for key in keys.chain(["place"]) {
            let [now0, sent, before, incoming] =
                [&now, &sent, before, incoming].map(|state| field(state, key));
            if now0 == incoming {
                continue;
            }
            let later = untouched
                || match remote {
                    Some(at) => instant(&local["updated_at"]).is_some_and(|here| here > at),
                    // Labels and filters have no time.
                    None => incoming == before,
                };
            // Changed here since the batch.
            let newer = now0 != sent;
            let stays = if newer {
                later || incoming == sent
            } else {
                later && incoming == before || !since
            };
            if stays {
                settled.keeps = true;
                if key == "place" {
                    settled.stays = true;
                    for k in PLACE {
                        settled.state[k] = now[k].clone();
                    }
                } else {
                    settled.state[key] = now0;
                }
                continue;
            }
            settled.takes = true;
            // Todoist chooses the next date of a repeating task.
            let date = closed && key == "due";
            settled.lost |= newer || !date && !create && now0 != before;
        }
        // A completion that Todoist does not have yet. Saving the task ends it.
        let waiting = !local["waiting"].is_null() && local["waiting"] != settled.synced;
        if waiting && settled.takes {
            settled.state = incoming.clone();
            settled.keeps = false;
            settled.stays = false;
            settled.lost = true;
        } else if waiting {
            settled.keeps = true;
        }
        settled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SENT: &str = "2026-12-01T12:00:00+00:00";
    /// Just after the batch: it arrived.
    const ARRIVED: &str = "2026-12-01T12:00:05Z";
    /// Later than the batch and everything here, unless a test says otherwise.
    const LATER: &str = "2026-12-05T12:00:00Z";
    const LAST: &str = "2026-12-10T12:00:00";

    fn row(id: &str, content: &str) -> Value {
        json!({"kind":"task","id":id,"version":2,"content":content,"description":"","project_id":"home",
 "priority":1,"labels":[],"checked":false,"child_order":0,"updated_at":"2026-12-01T11:59:00"})
    }
    fn linked(mut row: Value, remote: &str, change: Value) -> Value {
        row["remote"] = json!(remote);
        row["linked"] = json!(1);
        row["before"] = state(&row);
        row["synced"] = json!("2026-11-01T12:00:00");
        merge(&mut row, change);
        row
    }
    fn merge(row: &mut Value, change: Value) {
        for (k, v) in change.as_object().unwrap() {
            row[k] = v.clone();
        }
    }
    fn state(row: &Value) -> Value {
        let ids = ["home", "garden", "one", "two", "first", "second"];
        let refs = ids.map(|id| (id.to_owned(), format!("r-{id}"))).into();
        state::local(text(&row["kind"]).unwrap(), row, &refs).unwrap()
    }
    fn group(kind: &str, id: &str, more: Value) -> Value {
        let mut group = json!({"kind":kind,"id":id,"version":1,"linked":1,"remote":format!("r-{id}"),"name":id,
 "color":"charcoal","view_style":"list","is_favorite":false,"is_collapsed":false,
 "updated_at":"2026-11-01T12:00:00"});
        merge(&mut group, more);
        group["before"] = state(&group);
        group
    }
    /// Two projects, two sections in the first, and two tasks that can be parents.
    fn groups() -> Vec<Value> {
        let task = |id| linked(row(id, id), &format!("r-{id}"), json!({"linked":2}));
        vec![
            group("project", "home", json!({})),
            group("project", "garden", json!({})),
            group("section", "one", json!({"project_id":"home"})),
            group("section", "two", json!({"project_id":"home"})),
            task("first"),
            task("second"),
        ]
    }
    fn daily(change: Value) -> Value {
        let row = row("daily", "Daily");
        let mut row = linked(
            row,
            "r",
            json!({"due_date":"2026-12-01","due_string":"every day","due_is_recurring":true}),
        );
        row["before"] = state(&row);
        merge(&mut row, change);
        row
    }
    /// The batch that sent these rows as they are.
    fn batch(rows: &[&Value]) -> Value {
        let writes = rows.iter().map(|row| {
            let create = row["remote"].is_null();
            json!({"kind":row["kind"],"localId":row["id"],"remoteRef":if create{json!(format!("temp-{}",text(&row["id"]).unwrap()))}else{row["remote"].clone()},
 "localVersion":row["version"],"remoteState":if row["deleted_at"].is_null(){state(row)}else{Value::Null},"requires":["u"],
 "drop":!row["deleted_at"].is_null(),"syncedAt":text(&row["waiting"]).unwrap_or(SENT)})
        });
        let closes = rows.iter().filter(|row| !row["waiting"].is_null());
        let closes = closes.map(|row| json!({"type":"item_close","args":{"id":row["remote"]}}));
        let adds = rows.iter().filter(|row| row["remote"].is_null());
        let adds = adds.map(
            |row| json!({"type":"item_add","temp_id":format!("temp-{}",text(&row["id"]).unwrap())}),
        );
        json!({"plannedAt":SENT,"writes":writes.collect::<Vec<_>>(),"commands":closes.chain(adds).collect::<Vec<_>>()})
    }
    fn item(id: &str, content: &str, at: &str, more: Value) -> Value {
        let mut item = json!({"id":id,"content":content,"project_id":"r-home","updated_at":at});
        merge(&mut item, more);
        item
    }
    struct Result {
        rows: Vec<Value>,
        /// The type and the arguments of each command of the next push.
        sent: Vec<(String, Value)>,
        lost: usize,
    }
    impl Result {
        fn row(&self, id: &str) -> &Value {
            self.rows.iter().find(|row| row["id"] == id).unwrap()
        }
        fn kinds(&self) -> Vec<&str> {
            self.sent.iter().map(|(kind, _)| kind.as_str()).collect()
        }
    }
    /// Read this from Todoist, save it as the database does, and plan the push.
    fn read(mut rows: Vec<Value>, batch: &Value, data: Value) -> Result {
        let edits = pull::plan(&rows, &data, batch).unwrap();
        for edit in &edits {
            let at = rows.iter().position(|row| row["id"] == edit["id"]);
            let action = text(&edit["action"]).unwrap();
            if action == "drop" || action == "remove" {
                assert_eq!(rows[at.unwrap()]["version"], edit["version"]);
                rows.remove(at.unwrap());
                continue;
            }
            let at = at.unwrap_or_else(|| {
                rows.push(json!({"kind":edit["kind"],"id":edit["id"],"version":0}));
                rows.len() - 1
            });
            let now = &edit["state"];
            let row = &mut rows[at];
            if action == "save" {
                assert!(edit["version"].is_null() || edit["version"] == row["version"]);
                let version = row["version"].as_u64().unwrap() + 1;
                for (k, v) in now.as_object().unwrap() {
                    if k.ends_with("Id") || k == "due" || k == "childOrder" {
                        continue;
                    }
                    row[k] = v.clone();
                }
                merge(
                    row,
                    json!({"version":version,"linked":version,"waiting":null,"child_order":now["childOrder"],
 "due_date":now["due"]["date"],"due_string":edit["raw"]["due"]["string"],"due_is_recurring":!now["due"]["repeat"].is_null(),
 "project_id":edit["project"],"section_id":edit["section"],"parent_task_id":edit["parent"]}),
                );
            } else {
                row["linked"] = edit["version"].clone();
                if row["waiting"] == edit["syncedAt"] {
                    row["waiting"] = Value::Null;
                }
            }
            row["remote"] = edit["remote"].clone();
            row["before"] = now.clone();
        }
        // What the database would refuse.
        for row in &rows {
            let home = |key: &str| rows.iter().find(|other| other["id"] == row[key]);
            if row["deleted_at"].is_null() {
                for key in ["project_id", "section_id", "parent_task_id"] {
                    let Some(id) = text(&row[key]) else { continue };
                    let home = home(key).unwrap_or_else(|| panic!("{id} is gone"));
                    assert!(home["deleted_at"].is_null(), "{id} is deleted");
                    assert!(key == "project_id" || home["project_id"] == row["project_id"]);
                }
            }
        }
        let push = push::plan(&rows, &json!({}), false).unwrap();
        let sent = array(&push["commands"]).iter();
        let sent = sent.map(|cmd| (text(&cmd["type"]).unwrap().to_owned(), cmd["args"].clone()));
        Result {
            sent: sent.collect(),
            lost: edits.iter().filter(|edit| edit["lost"] == true).count(),
            rows,
        }
    }
    fn with(rows: &[&Value]) -> Vec<Value> {
        let rows = rows.iter().map(|row| (*row).clone());
        groups().into_iter().chain(rows).collect()
    }
    fn items(items: &[Value]) -> Value {
        json!({"items":items})
    }

    #[test]
    fn a_new_item_is_joined_only_in_its_own_place() {
        let mut one = row("a", "Call");
        let mut two = row("b", "Call");
        one["parent_task_id"] = json!("first");
        two["parent_task_id"] = json!("second");
        let sent = batch(&[&one, &two]);
        // Todoist's ids are in the other order.
        let there = [
            item("1", "Call", ARRIVED, json!({"parent_id":"r-second"})),
            item("2", "Call", ARRIVED, json!({"parent_id":"r-first"})),
        ];
        let result = read(with(&[&one, &two]), &sent, items(&there));
        assert_eq!(result.row("a")["remote"], "2");
        assert_eq!(result.row("b")["remote"], "1");
        assert!(result.sent.is_empty());

        // The same words in another section, in another project or under no task.
        one["parent_task_id"] = Value::Null;
        one["section_id"] = json!("one");
        let sent = batch(&[&one]);
        for place in [
            json!({"section_id":"r-two"}),
            json!({"project_id":"r-garden"}),
            json!({}),
        ] {
            let there = item("1", "Call", ARRIVED, place);
            let result = read(with(&[&one]), &sent, items(&[there]));
            assert!(result.row("a")["remote"].is_null());
            assert_eq!(result.kinds(), ["item_add"]);
        }
    }
    #[test]
    fn a_new_item_in_a_new_project_is_joined_with_it() {
        let project = json!({"kind":"project","id":"first","version":1,"name":"New"});
        let mut task = row("a", "Call");
        task["project_id"] = json!("shed");
        let mut project = project;
        project["id"] = json!("shed");
        let mut sent = batch(&[&project]);
        let write = json!({"kind":"task","localId":"a","remoteRef":"temp-a","localVersion":2,"requires":["u"],"syncedAt":SENT,
 "remoteState":{"content":"Call","projectId":sent["writes"][0]["remoteRef"],"sectionId":null,"parentId":null}});
        sent["writes"].as_array_mut().unwrap().push(write);
        let there = json!({"projects":[{"id":"p","name":"New","updated_at":ARRIVED}],
 "items":[item("1", "Call", ARRIVED, json!({"project_id":"p"}))]});
        let result = read(with(&[&project, &task]), &sent, there);
        assert_eq!(result.row("shed")["remote"], "p");
        assert_eq!(result.row("a")["remote"], "1");
        assert!(result.sent.is_empty());
        assert_eq!(result.rows.len(), 8);
    }
    #[test]
    fn a_new_item_is_joined_beside_a_change_of_its_place() {
        // The section was only folded, which has no command. The parent was refused.
        let section = groups().remove(2);
        let parent = linked(
            row("first", "first"),
            "r-first",
            json!({"section_id":"one","content":"Refused"}),
        );
        let mut task = row("a", "Call");
        task["section_id"] = json!("one");
        let mut below = row("b", "Dial");
        below["section_id"] = json!("one");
        below["parent_task_id"] = json!("first");
        let mut sent = batch(&[&section, &parent, &task, &below]);
        sent["writes"][0]["requires"] = json!([]);
        let mut rows = with(&[&task, &below]);
        rows[4] = parent;
        let place = json!({"section_id":"r-one"});
        let there = items(&[
            item("1", "Call", ARRIVED, place.clone()),
            item(
                "2",
                "Dial",
                ARRIVED,
                json!({"section_id":"r-one","parent_id":"r-first"}),
            ),
        ]);
        let result = read(rows, &sent, there);
        assert_eq!(result.row("a")["remote"], "1");
        assert_eq!(result.row("b")["remote"], "2");
        assert!(!result.kinds().contains(&"item_add"));
        assert_eq!(result.rows.len(), 8);
    }
    #[test]
    fn a_change_gives_way_only_to_a_later_one() {
        let here = linked(row("a", "Before"), "r", json!({"content":"Here"}));
        let sent = batch(&[&here]);
        let sync = |here: &Value, content, at| {
            let there = item("r", content, at, json!({}));
            read(with(&[here]), &sent, items(&[there]))
        };
        let result = sync(&here, "Here", ARRIVED);
        assert!(result.sent.is_empty() && result.lost == 0);
        let result = sync(&here, "There", LATER);
        assert_eq!(result.row("a")["content"], "There");
        assert!(result.sent.is_empty());
        assert_eq!(result.lost, 1);
        // Older than the batch.
        let result = sync(&here, "There", "2026-11-30T12:00:00Z");
        assert_eq!(result.sent[0].1, json!({"id":"r","content":"Here"}));
        assert_eq!(result.lost, 0);

        // Changed here once more: before and after Todoist's change.
        let mut newer = here.clone();
        merge(
            &mut newer,
            json!({"content":"Newer","version":3,"updated_at":LAST}),
        );
        let result = sync(&newer, "There", LATER);
        assert_eq!(result.sent[0].1, json!({"id":"r","content":"Newer"}));
        assert_eq!(result.lost, 0);
        newer["updated_at"] = json!("2026-12-02T12:00:00");
        let result = sync(&newer, "There", LATER);
        assert_eq!(result.row("a")["content"], "There");
        assert_eq!(result.lost, 1);
        // Only another field is later there, so both stay.
        let there = item("r", "Here", LATER, json!({"description":"Note"}));
        let result = read(with(&[&newer]), &sent, items(&[there]));
        assert_eq!(result.row("a")["content"], "Newer");
        assert_eq!(result.row("a")["description"], "Note");
        assert_eq!(
            result.sent,
            [("item_update".into(), json!({"id":"r","content":"Newer"}))]
        );
        assert_eq!(result.lost, 0);
    }
    #[test]
    fn a_change_to_a_deleted_item_is_told() {
        let here = linked(row("a", "Before"), "r", json!({"content":"Here"}));
        let gone = json!({"id":"r","is_deleted":true});
        let result = read(
            with(&[&here]),
            &batch(&[&here]),
            items(std::slice::from_ref(&gone)),
        );
        assert_eq!((result.rows.len(), result.lost), (6, 1));
        let mut deleted = here;
        deleted["deleted_at"] = json!("2026-12-01T11:59:00");
        let result = read(with(&[&deleted]), &batch(&[&deleted]), items(&[gone]));
        assert_eq!((result.rows.len(), result.lost), (6, 0));
    }
    #[test]
    fn a_change_taken_back_here_is_taken_back_there() {
        // Renamed, moved and completed by the batch, then not.
        let back = linked(
            row("a", "Before"),
            "r",
            json!({"version":3,"updated_at":LAST}),
        );
        let mut changed = back.clone();
        merge(
            &mut changed,
            json!({"version":2,"content":"Here","project_id":"garden","checked":true}),
        );
        let sent = batch(&[&changed]);
        let place = json!({"project_id":"r-garden","checked":true});
        for at in [ARRIVED, "2026-12-20T12:00:00Z"] {
            let there = item("r", "Here", at, place.clone());
            let result = read(with(&[&back]), &sent, items(&[there]));
            assert_eq!(
                result.sent,
                [
                    ("item_update".into(), json!({"id":"r","content":"Before"})),
                    ("item_move".into(), json!({"id":"r","project_id":"r-home"})),
                    ("item_uncomplete".into(), json!({"id":"r"})),
                ]
            );
            assert_eq!(result.row("a")["content"], "Before");
            assert_eq!(result.lost, 0);
        }
        // It never arrived.
        let there = item("r", "Before", LATER, json!({}));
        let result = read(with(&[&back]), &sent, items(&[there]));
        assert!(result.sent.is_empty());
    }
    fn due(day: &str) -> Value {
        json!({"due":{"date":day,"string":"every day","is_recurring":true}})
    }
    #[test]
    fn a_completion_of_a_repeating_task_counts_once() {
        let done = json!({"version":2,"due_date":"2026-12-02","waiting":SENT});
        let here = daily(done);
        let sent = batch(&[&here]);
        let sync = |here: &Value, day, at| {
            let there = item("r", "Daily", at, due(day));
            read(with(&[here]), &sent, items(&[there]))
        };
        // Todoist chooses the date.
        let result = sync(&here, "2026-12-03", ARRIVED);
        assert_eq!(result.row("daily")["due_date"], "2026-12-03");
        assert!(result.sent.is_empty() && result.lost == 0);
        // It did not arrive.
        let result = sync(&here, "2026-12-01", "2026-11-01T12:00:00Z");
        assert_eq!(result.kinds(), ["item_close"]);

        // Later changes here stay, and the task is not completed again.
        let mut newer = here.clone();
        merge(
            &mut newer,
            json!({"version":3,"updated_at":LAST,"content":"Evening","priority":3}),
        );
        let result = sync(&newer, "2026-12-03", ARRIVED);
        assert_eq!(result.row("daily")["due_date"], "2026-12-03");
        assert_eq!(result.row("daily")["content"], "Evening");
        assert_eq!(
            result.sent,
            [(
                "item_update".into(),
                json!({"id":"r","content":"Evening","priority":3})
            )]
        );
        assert_eq!(result.lost, 0);
        // Another date here.
        newer["due_date"] = json!("2026-12-24");
        let result = sync(&newer, "2026-12-03", ARRIVED);
        assert_eq!(result.row("daily")["due_date"], "2026-12-24");
        assert_eq!(result.kinds(), ["item_update"]);
        assert_eq!(result.sent[0].1["due"]["date"], "2026-12-24");
        assert_eq!(result.sent[0].1["content"], "Evening");
        assert_eq!(result.lost, 0);

        // Completed here once more: that one is sent.
        newer["waiting"] = json!("2026-12-10T12:00:00+00:00");
        let result = sync(&newer, "2026-12-03", ARRIVED);
        assert_eq!(result.kinds(), ["item_update", "item_close"]);
        assert_eq!(result.lost, 0);
        // But not over a later change there.
        let result = sync(&newer, "2026-12-30", "2026-12-20T12:00:00Z");
        assert!(result.sent.is_empty());
        assert_eq!(result.lost, 1);

        // Undone here.
        let undone = daily(json!({"version":3,"updated_at":LAST}));
        let result = sync(&undone, "2026-12-03", ARRIVED);
        assert_eq!(result.row("daily")["due_date"], "2026-12-01");
        assert_eq!(result.kinds(), ["item_update"]);
        assert_eq!(result.sent[0].1["due"]["date"], "2026-12-01");
        assert_eq!(result.lost, 0);
    }
    #[test]
    fn an_old_deletion_gives_way_to_a_later_change() {
        let here = linked(
            row("a", "Before"),
            "r",
            json!({"deleted_at":"2026-12-01T11:59:00","linked":1}),
        );
        let sent = batch(&[&here]);
        let sync = |content, at, sent: &Value| {
            let mut there = items(&[item("r", content, at, json!({}))]);
            there["full_sync"] = json!(true);
            read(with(&[&here]), sent, there)
        };
        let result = sync("There", LATER, &sent);
        let back = result.rows.iter().find(|row| row["remote"] == "r").unwrap();
        assert_eq!(back["content"], "There");
        assert!(back["deleted_at"].is_null());
        assert!(result.sent.is_empty());
        // No change, an older one, and a deletion that did not wait.
        for (content, at, sent) in [
            ("Before", LATER, &sent),
            ("There", "2026-11-30T12:00:00Z", &sent),
            ("There", LATER, &Value::Null),
        ] {
            assert_eq!(sync(content, at, sent).kinds(), ["item_delete"]);
        }
    }
    /// What Todoist has after these commands.
    fn there(data: &Value, sent: &[(String, Value)]) -> Vec<(String, Value)> {
        let mut all = vec![];
        for (kind, list) in [
            ("project", "projects"),
            ("section", "sections"),
            ("item", "items"),
        ] {
            for raw in array(&data[list]) {
                all.push((format!("{kind} {}", text(&raw["id"]).unwrap()), raw.clone()));
            }
        }
        for (command, args) in sent {
            let (kind, op) = command.split_once('_').unwrap();
            let name = format!("{kind} {}", text(&args["id"]).unwrap());
            if op == "move" {
                let item = &mut all.iter_mut().find(|(other, _)| *other == name).unwrap().1;
                for key in ["project_id", "section_id", "parent_id"] {
                    item[key] = args[key].clone();
                }
            }
            assert!(matches!(op, "move" | "delete"), "{command}");
            let mut gone = vec![name];
            while op == "delete"
                && let Some(next) = gone.pop()
            {
                let inside = |(_, raw): &&(String, Value)| {
                    [
                        ("project", "project_id"),
                        ("section", "section_id"),
                        ("item", "parent_id"),
                    ]
                    .iter()
                    .any(|(kind, key)| {
                        text(&raw[key]).is_some_and(|id| next == format!("{kind} {id}"))
                    })
                };
                gone.extend(all.iter().filter(inside).map(|(name, _)| name.clone()));
                all.retain(|(name, _)| *name != next);
            }
        }
        all
    }
    fn here(result: &Result) -> Vec<String> {
        let live = result.rows.iter().filter(|row| row["deleted_at"].is_null());
        let mut names: Vec<_> = live
            .map(|row| {
                let kind = text(&row["kind"]).unwrap().replace("task", "item");
                format!("{kind} {}", text(&row["remote"]).unwrap())
            })
            .collect();
        names.sort();
        names
    }
    #[test]
    fn a_deletion_takes_nothing_that_came_later() {
        // A project with a section and a task in each was deleted here. Todoist has a
        // task, one below it, one beside it, and one from here that was moved there.
        const DELETED: &str = "2026-12-03T12:00:00";
        let mut rows = groups();
        rows.push(group("section", "bed", json!({"project_id":"garden"})));
        rows.push(linked(row("old", "old"), "r-old", json!({"linked":2})));
        rows.push(linked(
            row("older", "older"),
            "r-older",
            json!({"linked":2}),
        ));
        for (at, section) in [(1, None), (6, None), (7, None), (8, Some("bed"))] {
            let row = &mut rows[at];
            if at > 6 {
                row["project_id"] = json!("garden");
                row["section_id"] = json!(section);
                row["before"]["projectId"] = json!("r-garden");
            }
            merge(row, json!({"deleted_at":DELETED,"version":3}));
        }
        let places = [
            json!({}),
            json!({"section_id":"r-bed"}),
            json!({"parent_id":"r-old"}),
            json!({"parent_id":"r-older","section_id":"r-bed"}),
        ];
        let mut tried = 0;
        for place in &places {
            for times in 0..16 {
                let at = |bit: u32| {
                    if times >> bit & 1 == 1 {
                        LATER
                    } else {
                        ARRIVED
                    }
                };
                let inside = |mut place: Value| {
                    place["project_id"] = json!("r-garden");
                    place
                };
                let mut below = inside(place.clone());
                below["parent_id"] = json!("new");
                let mut last = below.clone();
                last["parent_id"] = json!("below");
                let all = vec![
                    item("r-second", "second", "2026-11-01T12:00:00Z", json!({})),
                    item("r-old", "old", "2026-11-01T12:00:00Z", inside(json!({}))),
                    item(
                        "r-older",
                        "older",
                        "2026-11-01T12:00:00Z",
                        inside(json!({"section_id":"r-bed"})),
                    ),
                    item("new", "New", at(0), inside(place.clone())),
                    item("below", "Below", at(1), below),
                    item("r-first", "first", at(2), last),
                    item("beside", "Beside", at(3), inside(json!({}))),
                ];
                {
                    // The task from here was changed here too, before or after.
                    for changed in [None, Some("2026-12-02T12:00:00"), Some(LAST)] {
                        let mut rows = rows.clone();
                        if let Some(at) = changed {
                            merge(&mut rows[4], json!({"version":3,"updated_at":at}));
                        }
                        let data = json!({"full_sync":true,"items":all,"projects":[{"id":"r-home","name":"home"},{"id":"r-garden","name":"garden"}],
 "sections":[{"id":"r-one","name":"one","project_id":"r-home"},{"id":"r-two","name":"two","project_id":"r-home"},{"id":"r-bed","name":"bed","project_id":"r-garden"}]});
                        let name = format!("{place} {times:b} {changed:?}");
                        let result = read(rows, &Value::Null, data.clone());
                        let there = there(&data, &result.sent);
                        let mut names: Vec<_> =
                            there.iter().map(|(name, _)| name.clone()).collect();
                        names.sort();
                        assert_eq!(here(&result), names, "{name}");
                        let stays = |id: &str| names.contains(&format!("item {id}"));
                        assert!(stays("r-first") && stays("r-second"), "{name}");
                        for (bit, id) in [(0, "new"), (1, "below"), (3, "beside")] {
                            assert!(at(bit) == ARRIVED || stays(id), "{id}: {name}");
                        }
                        // The same place on both sides.
                        for row in result.rows.iter().filter(|row| row["kind"] == "task") {
                            let Some((_, raw)) = there.iter().find(|(name, _)| {
                                *name == format!("item {}", text(&row["remote"]).unwrap())
                            }) else {
                                continue;
                            };
                            let place = |key: &str| {
                                text(&row[key]).map(|id| result.row(id)["remote"].clone())
                            };
                            // A move names only the closest.
                            if !raw["parent_id"].is_null() || !raw["project_id"].is_null() {
                                assert_eq!(
                                    json!(place("parent_task_id")),
                                    raw["parent_id"],
                                    "{name}"
                                );
                            }
                            if !raw["project_id"].is_null() {
                                assert_eq!(json!(place("project_id")), raw["project_id"], "{name}");
                            }
                        }
                        tried += 1;
                    }
                }
            }
        }
        assert_eq!(tried, 4 * 16 * 3);
    }
    #[test]
    fn a_task_moved_out_of_a_deleted_project_is_only_moved() {
        let mut rows = groups();
        merge(&mut rows[1], json!({"deleted_at":LAST,"version":2}));
        let mut task = row("a", "Before");
        task["project_id"] = json!("garden");
        let task = linked(
            task,
            "r",
            json!({"project_id":"home","version":3,"updated_at":LAST}),
        );
        rows.push(task);
        // Changed at Todoist in the meantime. That is not for this sync to undo.
        let mut place = due("2026-12-24");
        merge(
            &mut place,
            json!({"project_id":"r-garden","priority":4,"checked":true}),
        );
        let there = items(&[item("r", "There", LATER, place)]);
        let result = read(rows, &Value::Null, there);
        assert_eq!(
            result.sent[0],
            ("item_move".into(), json!({"id":"r","project_id":"r-home"}))
        );
        assert_eq!(result.kinds(), ["item_move", "project_delete"]);
    }
    #[test]
    fn a_deleted_project_comes_back_only_from_a_full_read() {
        let mut rows = groups();
        merge(
            &mut rows[1],
            json!({"deleted_at":"2026-12-03T12:00:00","version":2}),
        );
        let garden = json!({"project_id":"r-garden"});
        let early = items(&[item("new", "New", ARRIVED, garden.clone())]);
        let result = read(rows.clone(), &Value::Null, early);
        assert_eq!(result.rows.len(), rows.len());
        assert_eq!(result.kinds(), ["project_delete"]);
        let mut late = items(&[item("new", "New", LATER, garden)]);
        late["projects"] = json!([{"id":"r-garden","name":"garden"}]);
        assert!(pull::plan(&rows, &late, &Value::Null).is_err());
        late["full_sync"] = json!(true);
        assert!(
            read(rows.clone(), &Value::Null, late.clone())
                .sent
                .is_empty()
        );
        // Todoist does not show the project. That does not stop the others.
        late["projects"] = json!([]);
        assert_eq!(
            read(rows.clone(), &Value::Null, late).rows.len(),
            rows.len()
        );
    }
    #[test]
    fn a_full_read_keeps_what_only_the_first_one_has() {
        let first = json!({"sync_token":"first","items":[{"id":"1","checked":true},{"id":"2","is_deleted":true},{"id":"3","content":"Before"}],
 "notes":[{"id":"n","is_deleted":true}],"view_options":[{"view_type":"today"}]});
        let mut full = json!({"sync_token":"full","full_sync":true,"items":[{"id":"3","content":"After"}],"projects":[],"notes":[],
 "view_options":[{"view_type":"today","sorted_by":"priority"}]});
        pull::add_missing(&mut full, &first);
        assert_eq!(
            full,
            json!({"sync_token":"first","full_sync":true,"projects":[],"notes":[{"id":"n","is_deleted":true}],
 "items":[{"id":"3","content":"After"},{"id":"1","checked":true},{"id":"2","is_deleted":true}],"view_options":[{"view_type":"today","sorted_by":"priority"}]})
        );
    }
    #[test]
    fn a_sync_without_a_change_changes_nothing() {
        let daily = daily(json!({}));
        let rows = with(&[&daily]);
        let mut water = item("r", "Daily", LATER, due("2026-12-01"));
        water["child_order"] = json!(0);
        let data = json!({"items":[item("r-first","first",LATER,json!({})),item("r-second","second",LATER,json!({})),water],
 "projects":[{"id":"r-home","name":"home"},{"id":"r-garden","name":"garden"}],
 "sections":[{"id":"r-one","name":"one","project_id":"r-home"},{"id":"r-two","name":"two","project_id":"r-home"}]});
        for full in [false, true] {
            let mut data = data.clone();
            data["full_sync"] = json!(full);
            assert!(pull::plan(&rows, &data, &Value::Null).unwrap().is_empty());
            assert!(read(rows.clone(), &Value::Null, data).sent.is_empty());
        }
    }
    #[test]
    fn a_moved_section_or_parent_does_not_stop_the_sync() {
        let mut rows = groups();
        rows[2]["project_id"] = json!("garden");
        rows[4]["project_id"] = json!("garden");
        rows[4]["section_id"] = json!("one");
        for at in [2, 4] {
            rows[at]["version"] = json!(3);
            rows[at]["updated_at"] = json!(LAST);
        }
        let there = items(&[
            item("1", "In the section", LATER, json!({"section_id":"r-one"})),
            item("2", "Below the task", LATER, json!({"parent_id":"r-first"})),
            item(
                "3",
                "Both",
                LATER,
                json!({"parent_id":"r-second","section_id":"r-one"}),
            ),
        ]);
        let result = read(rows.clone(), &Value::Null, there);
        let place = |remote: &str| {
            let row = result.rows.iter().find(|row| row["remote"] == remote);
            let row = row.unwrap();
            json!([row["project_id"], row["section_id"], row["parent_task_id"]])
        };
        assert_eq!(place("1"), json!(["garden", "one", null]));
        assert_eq!(place("2"), json!(["garden", "one", "first"]));
        assert_eq!(place("3"), json!(["home", null, "second"]));

        // Each below the other.
        let mut rows = groups();
        merge(
            &mut rows[4],
            json!({"parent_task_id":"second","version":3,"updated_at":"2026-12-02T12:00:00"}),
        );
        let there = item("r-second", "second", LATER, json!({"parent_id":"r-first"}));
        let result = read(rows, &Value::Null, items(&[there]));
        assert!(result.row("second")["parent_task_id"].is_null());
    }
}
