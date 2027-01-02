//! Always read before writing, including on a retry after a lost insert
//! response. Never use an ID from an unscoped mutation as proof of ownership.
use super::*;

/// Why something was not sent.
enum Problem {
    /// There was no usable answer, or something changed here meanwhile. The sync failed.
    Failed,
    /// Hardcover answered, and does not take this one. The others are sent.
    Refused,
    /// The book is no longer on the shelf there.
    NoBook,
    /// The book is, and this read of it is not.
    NoRead,
    /// So much is gone that the answers are rather wrong.
    TooMuchGone,
}
impl From<()> for Problem {
    fn from(_: ()) -> Self {
        Self::Failed
    }
}
/// From so many on it is more than a problem of single books.
const REFUSALS: u64 = 5;
/// So much may be gone in one sync. A push does not read the shelf before, so nothing else
/// stops it when Hardcover says by mistake that nothing is there. What is left waits for the
/// next sync.
const GONE: usize = 5;

#[derive(Default)]
struct Budget {
    writes: u16,
    deletes: u16,
    bulk: u16,
}
fn response<'a>(v: &'a Value, key: &str, expected: Option<i32>) -> Result<&'a Value, Problem> {
    let r = &v[key];
    let n = id(&r["id"]).ok_or(Problem::Refused)?;
    if expected.is_some_and(|e| e != n) || (!r["error"].is_null() && r["error"] != "") {
        return Err(Problem::Refused);
    }
    Ok(r)
}
/// Whether an entry of the shelf is of this book. When two books become one at Hardcover, the
/// entry gets the number of the other one, or its book says which one that is. Its own number
/// stays, and the next time that the whole shelf is read, the book here changes too.
fn is_of(entry: &Value, book: Option<i32>) -> bool {
    let merged = !entry["merged_at"].is_null();
    id(&entry["book_id"]) == book
        || id(&entry["book"]["canonical_id"]) == book
        || merged && id(&entry["original_book_id"]) == book
}
fn field_changes(a: &Value, b: &Value) -> bool {
    a["review"] != b["review"] || a["reviewHasSpoilers"] != b["reviewHasSpoilers"]
}
impl Run<'_> {
    async fn current(&mut self, row: &Value, book: bool) -> Result<Value, Problem> {
        let parent = if book { &row["remote"] } else { &row["parent"] };
        let create = book && parent.is_null();
        let data = if create {
            self.query(
                include_str!("shelf_by_book.graphql"),
                json!({"userId":self.profile,"bookIds":[id(&row["book"]).ok_or(())?],"limit":2}),
            )
            .await?
        } else {
            self.query(
                include_str!("shelf_by_id.graphql"),
                json!({"userId":self.profile,"ids":[id(parent).ok_or(())?]}),
            )
            .await?
        };
        match data["user_books"].as_array().ok_or(())?.as_slice() {
            [] if create => Ok(Value::Null),
            [] => Err(Problem::NoBook),
            [v] if id(&v["user_id"]) == Some(self.profile)
                && id(&v["id"]).is_some()
                && (create || id(&v["id"]) == id(parent))
                && (!book || is_of(v, id(&row["book"]))) =>
            {
                let mut item = v.clone();
                if !book {
                    self.fetch_reads(&mut item).await?
                }
                Ok(item)
            }
            _ => Err(Problem::Refused),
        }
    }
    /// Whether the book that could not be added does not exist. Hardcover gives the same errors
    /// for that and when it breaks, so ask for the book itself. Without any answer it is clear.
    async fn no_such_book(&mut self, book: &Value) -> Result<bool, ()> {
        if !self.client.objected {
            return Ok(false);
        }
        let data = self
            .query(
                include_str!("../books.graphql"),
                json!({"ids":[book],"limit":1}),
            )
            .await?;
        let found = data["books"].as_array().ok_or(())?;
        Ok(found
            .first()
            .is_none_or(|found| !found["canonical_id"].is_null()))
    }
    /// Whether so much was gone that the answers are rather wrong.
    pub(super) fn too_much_gone(&self) -> bool {
        self.gone > GONE
    }
    /// Forget that this is at Hardcover too. It is new there after that.
    async fn unlink(&mut self, row: &Value, book: bool) -> Result<Value, Problem> {
        self.gone += 1;
        if self.too_much_gone() {
            return Err(Problem::TooMuchGone);
        }
        let kind = if book { "entry" } else { "session" };
        self.step("ack", json!({"kind":kind,"local":row["local"],"expected":row["remote"],"version":row["version"],"deleted":true}))
            .await?;
        let mut new = row.clone();
        new["remote"] = Value::Null;
        new["before"] = Value::Null;
        Ok(new)
    }
    /// Send one change. What is gone at Hardcover is done if it was removed here as well, and
    /// otherwise added again, because the change here is not there yet. Returns the book if
    /// it has to be added before this read of it.
    async fn deliver(
        &mut self,
        row: &Value,
        book: bool,
        budget: &mut Budget,
        review: bool,
    ) -> Result<Option<Value>, Problem> {
        let gone = match self.transmit(row, book, budget, review).await {
            Ok(()) => return Ok(None),
            Err(problem @ (Problem::NoBook | Problem::NoRead)) => problem,
            Err(problem) => return Err(problem),
        };
        // It is there, and only does not show yet.
        let entry = if book { &row["remote"] } else { &row["parent"] };
        if matches!(gone, Problem::NoBook) && id(entry).is_some_and(|n| self.added.contains(&n)) {
            return Err(Problem::Failed);
        }
        if matches!(gone, Problem::NoBook) && !book && row["deleted"] != true {
            let found = self
                .step("local", json!({"remote":row["parent"],"aliases":[]}))
                .await?;
            let parent = &found["entry"];
            // An earlier read of it was here already.
            if parent.is_null() {
                return Ok(None);
            }
            return Ok(Some(self.unlink(parent, true).await?));
        }
        let new = self.unlink(row, book).await?;
        if row["deleted"] != true {
            self.transmit(&new, book, budget, review).await?;
        }
        Ok(None)
    }
    async fn transmit(
        &mut self,
        row: &Value,
        book: bool,
        budget: &mut Budget,
        review: bool,
    ) -> Result<(), Problem> {
        let local = &row["state"];
        let creating = row["remote"].is_null();
        let bulk = book && creating && row["imported"] == true;
        let delete = row["deleted"] == true;
        let kind = if book { "entry" } else { "session" };
        let index = usize::from(!book);
        if bulk && budget.bulk >= 150 {
            self.continuation = true;
            return Ok(());
        }
        if delete && budget.deletes >= 50 || !delete && !bulk && budget.writes >= 25 {
            return Ok(());
        }
        let snapshot = self.current(row, book).await?;
        let edition = id(&snapshot["edition_id"]);
        let remote = if book {
            snapshot.clone()
        } else {
            let reads = pull::reads(&snapshot)?;
            let mut matches = reads.iter().filter(|r| {
                if creating {
                    pull::same_read(local, &session(r, edition))
                } else {
                    id(&r["id"]) == id(&row["remote"])
                }
            });
            let read = matches.next().cloned().unwrap_or_default();
            if matches.next().is_some() {
                return Err(Problem::Refused);
            }
            if !creating && read.is_null() {
                return Err(Problem::NoRead);
            }
            read
        };
        let prior = if remote.is_null() {
            Value::Null
        } else if book {
            entry(&remote).ok_or(())?
        } else {
            session(&remote, edition)
        };
        let key = if remote.is_null() {
            None
        } else {
            Some(id(&remote["id"]).ok_or(())?)
        };
        let mut check = json!({"kind":kind,"local":row["local"],"expected":row["remote"],"version":row["version"]});
        // A changed provider record needs the pull merge, even when a local
        // tombstone is pending. A previous write may already have succeeded.
        if key.is_some()
            && (creating || !equal(&prior, &row["before"]))
            && (delete || !equal(&prior, local))
        {
            return Ok(());
        }
        self.step("check", check.clone()).await?;
        if delete {
            let n = key.ok_or(())?;
            let (doc, name) = if book {
                (include_str!("delete_entry.graphql"), "delete_user_book")
            } else {
                (include_str!("delete_read.graphql"), "delete_user_book_read")
            };
            budget.deletes += 1;
            let data = self.query(doc, json!({"id":n})).await?;
            response(&data, name, key)?;
            check["deleted"] = json!(true);
            self.step("ack", check).await?;
            self.sent[index] += 1;
            return Ok(());
        }
        let there = id(&remote["book_id"]).or(id(&row["book"]));
        let mut object = write(local, &prior, book, key.is_none(), review);
        let mut saved = remote;
        let writing = object != json!({});
        if writing {
            let (doc, args, name) = match (book, key) {
                (true, None) => {
                    object["book_id"] = row["book"].clone();
                    if bulk {
                        object["imported"] = json!(true)
                    }
                    (
                        include_str!("insert_entry.graphql"),
                        json!({"object":object}),
                        "insert_user_book",
                    )
                }
                (true, Some(n)) => (
                    include_str!("update_entry.graphql"),
                    json!({"id":n,"object":object}),
                    "update_user_book",
                ),
                (false, None) => (
                    include_str!("insert_read.graphql"),
                    json!({"userBookId":id(&row["parent"]).ok_or(())?,"read":object}),
                    "insert_user_book_read",
                ),
                (false, Some(n)) => (
                    include_str!("update_read.graphql"),
                    json!({"id":n,"object":object}),
                    "update_user_book_read",
                ),
            };
            if bulk {
                budget.bulk += 1
            } else {
                budget.writes += 1
            }
            let data = match self.query(doc, args).await {
                Err(()) if book && key.is_none() && self.no_such_book(&row["book"]).await? => {
                    return Err(Problem::Refused);
                }
                answer => answer?,
            };
            let result = response(&data, name, key)?;
            saved = result[if book { "user_book" } else { "user_book_read" }].clone();
            if id(&saved["id"]) != id(&result["id"]) {
                return Err(Problem::Refused);
            }
            if book && key.is_none() {
                self.added.extend(id(&saved["id"]));
            }
        }
        let n = id(&saved["id"]).ok_or(())?;
        let actual = if book {
            if id(&saved["user_id"]) != Some(self.profile) || id(&saved["book_id"]) != there {
                return Err(Problem::Refused);
            }
            entry(&saved).ok_or(())?
        } else {
            session(&saved, edition)
        };
        let pending = book && field_changes(local, &actual);
        check["remote"] = json!(n.to_string());
        check["before"] = actual;
        check["remoteAt"] = if book { saved } else { snapshot }["updated_at"].clone();
        check["dirty"] = json!(pending);
        self.step("ack", check.clone()).await?;
        // Hardcover only accepts reviews in an update. Save the link first so
        // a failed second write can't turn into another insert.
        if key.is_none()
            && pending
            && review
            && budget.writes < 25
            && check["before"]["visibility"] == local["visibility"]
        {
            check["expected"] = check["remote"].clone();
            self.step("check", check.clone()).await?;
            let object = json!({"review_markdown":local["review"],"review_has_spoilers":local["reviewHasSpoilers"]});
            budget.writes += 1;
            let data = self
                .query(
                    include_str!("update_entry.graphql"),
                    json!({"id":n,"object":object}),
                )
                .await?;
            let item = &response(&data, "update_user_book", Some(n))?["user_book"];
            if id(&item["user_id"]) != Some(self.profile)
                || id(&item["id"]) != Some(n)
                || id(&item["book_id"]) != there
            {
                return Err(Problem::Refused);
            }
            let actual = entry(item).ok_or(())?;
            check["dirty"] = json!(field_changes(local, &actual));
            check["before"] = actual;
            check["remoteAt"] = item["updated_at"].clone();
            self.step("ack", check).await?;
        }
        // Only now: what Hardcover refuses or answers wrongly is not sent as well.
        if writing {
            self.sent[index] += 1;
        }
        Ok(())
    }
    pub(super) async fn send(&mut self) -> Result<(), ()> {
        let mut budget = Budget::default();
        let review = self.grant["scopes"]
            .as_array()
            .is_some_and(|v| v.iter().any(|s| s == "write:reviews"));
        let entries = self.step("outbox", json!({"kind":"entry"})).await?;
        self.each(&entries, true, &mut budget, review).await?;
        let reads = self.step("outbox", json!({"kind":"session"})).await?;
        let mut again = self.each(&reads, false, &mut budget, review).await?;
        // Each round has found another book gone, so `GONE` ends this.
        while !again.is_empty() {
            self.each(&json!(again), true, &mut budget, review).await?;
            let reads = self.step("outbox", json!({"kind":"session"})).await?;
            again = self.each(&reads, false, &mut budget, review).await?;
        }
        // The rest is sent before that, so that removals hold up nothing behind them.
        if self.refused.iter().sum::<u64>() >= REFUSALS {
            return Err(());
        }
        Ok(())
    }
    /// Returns the books to add again.
    async fn each(
        &mut self,
        rows: &Value,
        book: bool,
        budget: &mut Budget,
        review: bool,
    ) -> Result<Vec<Value>, ()> {
        let mut again = vec![];
        for row in rows.as_array().ok_or(())? {
            if self.requests >= 399 {
                break;
            }
            if self.was_refused(row) {
                continue;
            }
            match self.deliver(row, book, budget, review).await {
                Ok(parent) => again.extend(parent),
                Err(Problem::Refused) => {
                    self.refused[usize::from(!book)] += 1;
                    self.keep_refusal(row);
                }
                Err(problem) => {
                    self.failed += 1;
                    if self.failed >= 5 || matches!(problem, Problem::TooMuchGone) {
                        return Err(());
                    }
                }
            }
        }
        Ok(again)
    }
    /// What Hardcover refused is tried again after a day, after another change of it here, or
    /// when the person asks for a sync, and never twice in one sync. Until then the history
    /// has it only once.
    fn was_refused(&self, row: &Value) -> bool {
        let Some(last) = text(&row["local"]).and_then(|local| self.cursor["refused"].get(local))
        else {
            return false;
        };
        let started = &self.grant["started"];
        last["version"] == row["version"]
            && (last["at"] == *started || !self.asked && within_a_day(&last["at"], started))
    }
    fn keep_refusal(&mut self, row: &Value) {
        let Some(local) = text(&row["local"]) else {
            return;
        };
        let started = &self.grant["started"];
        let mut all = self.cursor["refused"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        all.retain(|_, last| within_a_day(&last["at"], started));
        all.insert(local.into(), json!({"version":row["version"],"at":started}));
        self.cursor["refused"] = json!(all);
    }
}
#[test]
fn reject_wrong_or_failed_ack() {
    for v in [
        json!({"op":{"id":4,"error":"denied"}}),
        json!({"op":{"id":3}}),
        json!({}),
    ] {
        assert!(response(&v, "op", Some(4)).is_err())
    }
}
