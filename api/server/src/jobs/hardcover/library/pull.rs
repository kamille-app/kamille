use super::*;
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, BTreeSet};

fn cursor(s: &str) -> Option<(&str, i32)> {
    let (ts, key) = s.rsplit_once('|')?;
    ts.parse::<DateTime<Utc>>().ok()?;
    Some((ts, key.parse::<i32>().ok().filter(|n| *n > 0)?))
}
fn newer(a: &str, b: &str) -> bool {
    let point = |s: &str| {
        let (ts, key) = cursor(s)?;
        Some((ts.parse::<DateTime<Utc>>().ok()?, key))
    };
    point(a) > point(b)
}
pub(super) fn reads(v: &Value) -> Result<Vec<Value>, ()> {
    v["user_book_reads"].as_array().cloned().ok_or(())
}
pub(super) fn same_read(a: &Value, b: &Value) -> bool {
    equal(a, b)
        || (a["finishedOn"].is_null() && b["finishedOn"].is_null())
        || (!a["finishedOn"].is_null()
            && a["finishedOn"] == b["finishedOn"]
            && (a["startedOn"] == b["startedOn"]
                || a["startedOn"].is_null()
                || b["startedOn"].is_null()))
}
impl Run<'_> {
    pub(super) async fn fetch_reads(&mut self, row: &mut Value) -> Result<(), ()> {
        let mut all = reads(row)?;
        if all.len() >= 15 || number(&row["read_count"]).unwrap_or(0) > all.len() as i64 {
            let mut offset = all.iter().filter_map(|v| id(&v["id"])).max().unwrap_or(0);
            loop {
                let page = self
                    .query(
                        include_str!("reads.graphql"),
                        json!({"userBookId":row["id"],"after":offset,"limit":100}),
                    )
                    .await?;
                let more = page["user_book_reads"].as_array().ok_or(())?;
                for item in more {
                    offset = id(&item["id"]).filter(|n| *n > offset).ok_or(())?;
                    all.push(item.clone());
                    if all.len() > 1000 {
                        return Err(());
                    }
                }
                if more.len() < 100 {
                    break;
                }
            }
        }
        row["user_book_reads"] = json!(all);
        Ok(())
    }
    async fn save(
        &mut self,
        local: &Value,
        remote: &Value,
        mut data: Value,
        protect_open: bool,
    ) -> Result<Value, ()> {
        let is_book = data["kind"] == "entry";
        if local["deleted"] == true {
            return Ok(Value::Null);
        }
        let newer = later(&data["remoteAt"], &local["at"]);
        let old = &local["state"];
        let agreed = &local["before"];
        let next = if local.is_null() {
            remote.clone()
        } else if local["remote"].is_null() {
            first(old, remote, newer, protect_open)
        } else if equal(agreed, remote) || local["linked"] != local["version"] && !newer {
            old.clone()
        } else {
            remote.clone()
        };
        let dirty = !equal(&next, remote);
        let changed = !equal(old, &next) || is_book && local["book"] != data["book"];
        data["local"] = local["local"].clone();
        data["expected"] = local["remote"].clone();
        data["version"] = local["version"].clone();
        data["before"] = remote.clone();
        data["at"] = if dirty {
            local["at"].clone()
        } else {
            data["remoteAt"].clone()
        };
        data["state"] = next;
        data["dirty"] = json!(dirty);
        data["change"] = json!(changed);
        let saved = self.step("save", data).await?;
        if changed {
            let n = if is_book { 0 } else { 1 };
            let i = usize::from(!local.is_null());
            self.changes[n][i] += 1;
        }
        Ok(saved)
    }
    pub(super) async fn apply(&mut self, row: &Value) -> Result<Vec<String>, ()> {
        let key = id(&row["id"]).ok_or(())?.to_string();
        let book = facts(&row["book"]).ok_or(())?;
        let mut aliases = vec![book["id"].to_string()];
        if let Some(n) = id(&row["book_id"]) {
            aliases.push(n.to_string())
        }
        if !row["merged_at"].is_null()
            && let Some(n) = id(&row["original_book_id"])
        {
            aliases.push(n.to_string())
        }
        let remote = entry(row).ok_or(())?;
        let all = reads(row)?;
        let local = self
            .step(
                "local",
                json!({"remote":key,"book":book["id"],"aliases":aliases}),
            )
            .await?;
        let sessions = local["sessions"].as_array().ok_or(())?;
        let protect_open = sessions
            .iter()
            .any(|v| v["deleted"] == false && v["state"]["finishedOn"].is_null())
            && all.iter().all(|v| !v["finished_at"].is_null());
        let at = &row["updated_at"];
        let saved = self
            .save(
                &local["entry"],
                &remote,
                json!({"kind":"entry","remote":key,"remoteAt":at,"book":book["id"]}),
                protect_open,
            )
            .await?;
        let mut seen = vec![];
        let mut used = BTreeSet::new();
        for read in all {
            let key = id(&read["id"]).ok_or(())?.to_string();
            seen.push(key.clone());
            if saved.is_null() {
                continue;
            }
            let state = session(&read, id(&row["edition_id"]));
            let matched = sessions
                .iter()
                .find(|v| v["remote"] == key)
                .or_else(|| {
                    sessions.iter().find(|v| {
                        v["deleted"] == false
                            && v["remote"].is_null()
                            && !used.contains(&v["local"].to_string())
                            && same_read(&v["state"], &state)
                    })
                })
                .unwrap_or(&Value::Null);
            if !matched.is_null() {
                used.insert(matched["local"].to_string());
            }
            self.save(
                matched,
                &state,
                json!({"kind":"session","parent":saved,"remote":key,"remoteAt":at}),
                false,
            )
            .await?;
        }
        Ok(seen)
    }
    async fn ingest(&mut self, mut row: Value) -> Result<Vec<String>, ()> {
        self.fetch_reads(&mut row).await?;
        let mut book = row["book"].clone();
        if let Some(target) = id(&book["canonical_id"]).filter(|n| Some(*n) != id(&book["id"])) {
            let v = self
                .query(
                    include_str!("../books.graphql"),
                    json!({"ids":[target],"limit":1}),
                )
                .await?;
            book = v["books"][0].clone();
            if id(&book["id"]) != Some(target) {
                return Err(());
            }
            row["book"] = book.clone();
        }
        let record = facts(&book).ok_or(())?;
        sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_book_cache($1,true,$2)")
            .bind(record)
            .bind(Utc::now().naive_utc())
            .fetch_one(self.db)
            .await
            .map_err(|_| ())?;
        self.apply(&row).await
    }
    /// The books that changed here, or have a read that did. If they are gone at Hardcover,
    /// they are added again with all their reads, so no read may go before.
    async fn to_add_again(&self) -> Result<Vec<String>, ()> {
        let mut books = vec![];
        for (kind, of) in [("entry", "remote"), ("session", "parent")] {
            let rows = self.step("outbox", json!({"kind":kind})).await?;
            let changed = rows.as_array().ok_or(())?.iter();
            let kept = changed.filter(|row| row["deleted"] != true);
            books.extend(kept.filter_map(|row| text(&row[of]).map(str::to_owned)));
        }
        Ok(books)
    }
    pub(super) async fn pull(&mut self) -> Result<(), ()> {
        let mut after = text(&self.cursor["since"]).unwrap_or_default().to_owned();
        self.full = self.grant["incremental"] != true || cursor(&after).is_none();
        let mut seen = BTreeSet::new();
        let mut read_ids = BTreeMap::new();
        let mut key = 0;
        let mut retry = BTreeSet::new();
        let mut pending = self.cursor["refetchIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(id)
            .collect::<BTreeSet<_>>();
        if self.full {
            pending.clear();
            self.cursor["fullAttemptAt"] = self.grant["started"].clone();
        }
        let mut next = after.clone();
        loop {
            let (q, vars) = if self.full {
                (
                    include_str!("full.graphql"),
                    json!({"userId":self.profile,"limit":25,"after":key}),
                )
            } else {
                let (stamp, n) = cursor(&after).ok_or(())?;
                (
                    include_str!("changes.graphql"),
                    json!({"userId":self.profile,"limit":25,"after":stamp,"afterId":n}),
                )
            };
            let data = self.query(q, vars).await?;
            let page = data["user_books"]
                .as_array()
                .filter(|p| p.len() <= 25)
                .ok_or(())?;
            for row in page {
                let n = id(&row["id"]).ok_or(())?;
                let point = format!("{}|{n}", text(&row["updated_at"]).ok_or(())?);
                if cursor(&point).is_none()
                    || self.full && n <= key
                    || !self.full && !newer(&point, &after)
                {
                    return Err(());
                }
                key = n;
                after = point.clone();
                if newer(&point, &next) {
                    next = point
                }
                pending.remove(&n);
                seen.insert(n.to_string());
                match self.ingest(row.clone()).await {
                    Ok(v) => {
                        read_ids.insert(n.to_string(), v);
                    }
                    Err(()) => {
                        retry.insert(n);
                    }
                }
            }
            if page.len() < 25 {
                break;
            }
        }
        if !self.full {
            let ids = pending.into_iter().collect::<Vec<_>>();
            for batch in ids.chunks(25) {
                let data = self
                    .query(
                        include_str!("by_id.graphql"),
                        json!({"userId":self.profile,"ids":batch,"limit":batch.len()}),
                    )
                    .await?;
                for row in data["user_books"].as_array().ok_or(())? {
                    let n = id(&row["id"]).filter(|n| batch.contains(n)).ok_or(())?;
                    match self.ingest(row.clone()).await {
                        Ok(v) => {
                            read_ids.insert(n.to_string(), v);
                        }
                        Err(()) => {
                            retry.insert(n);
                        }
                    }
                }
            }
            let mut present = BTreeSet::new();
            let mut last = 0;
            loop {
                let data = self
                    .query(
                        include_str!("ids.graphql"),
                        json!({"userId":self.profile,"after":last,"limit":1000}),
                    )
                    .await?;
                let rows = data["user_books"].as_array().ok_or(())?;
                for row in rows {
                    last = id(&row["id"]).filter(|n| *n > last).ok_or(())?;
                    present.insert(last.to_string());
                }
                if rows.len() < 1000 {
                    break;
                }
            }
            if !seen.is_subset(&present) {
                return Err(());
            }
            seen = present;
        }
        self.cursor["refetchIds"] = json!(retry);
        self.failed += retry.len() as u64;
        if !retry.is_empty() {
            return Err(());
        }
        // An empty shelf is rather a mistake, and `prune` refuses it.
        if !seen.is_empty() {
            seen.extend(self.to_add_again().await?);
        }
        let removed = self
            .step("prune", json!({"ids":seen,"reads":read_ids}))
            .await?;
        if removed["empty"] == true {
            return Err(());
        }
        self.changes[0][2] = removed["entries"].as_u64().unwrap_or(0);
        self.changes[1][2] = removed["sessions"].as_u64().unwrap_or(0);
        self.cursor["complete"] = json!(true);
        if !next.is_empty() {
            self.cursor["since"] = json!(next)
        }
        Ok(())
    }
}
#[test]
fn preserve_fractional_seconds() {
    let s = "2026-12-20T00:00:00.002011Z|72";
    assert_eq!(cursor(s), Some(("2026-12-20T00:00:00.002011Z", 72)));
    assert!(newer(s, "2026-12-20T00:00:00.002010Z|73"));
    assert!(newer(s, "2026-12-20T00:00:00.002011Z|71"));
}
