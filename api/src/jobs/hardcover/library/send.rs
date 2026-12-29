//! Always read before writing, including on a retry after a lost insert
//! response. Never use an ID from an unscoped mutation as proof of ownership.
use super::*;

#[derive(Default)]
struct Budget {
    writes: u16,
    deletes: u16,
    bulk: u16,
}
fn response<'a>(v: &'a Value, key: &str, expected: Option<i32>) -> Result<&'a Value, ()> {
    let r = &v[key];
    let n = id(&r["id"]).ok_or(())?;
    if expected.is_some_and(|e| e != n) || (!r["error"].is_null() && r["error"] != "") {
        return Err(());
    }
    Ok(r)
}
fn field_changes(a: &Value, b: &Value) -> bool {
    a["review"] != b["review"] || a["reviewHasSpoilers"] != b["reviewHasSpoilers"]
}
impl Run<'_> {
    async fn current(&mut self, row: &Value, book: bool) -> Result<Value, ()> {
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
            [v] if id(&v["user_id"]) == Some(self.profile)
                && id(&v["id"]).is_some()
                && (create || id(&v["id"]) == id(parent))
                && (!book || id(&v["book_id"]) == id(&row["book"])) =>
            {
                let mut item = v.clone();
                if !book {
                    self.fetch_reads(&mut item).await?
                }
                Ok(item)
            }
            _ => Err(()),
        }
    }
    async fn transmit(
        &mut self,
        row: &Value,
        book: bool,
        budget: &mut Budget,
        review: bool,
    ) -> Result<(), ()> {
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
            if matches.next().is_some() || (!creating && read.is_null()) {
                return Err(());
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
        let mut object = write(local, &prior, book, key.is_none(), review);
        let mut saved = remote;
        if object != json!({}) {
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
            let data = self.query(doc, args).await?;
            let result = response(&data, name, key)?;
            saved = result[if book { "user_book" } else { "user_book_read" }].clone();
            if id(&saved["id"]) != id(&result["id"]) {
                return Err(());
            }
            self.sent[index] += 1;
        }
        let n = id(&saved["id"]).ok_or(())?;
        let actual = if book {
            if id(&saved["user_id"]) != Some(self.profile)
                || id(&saved["book_id"]) != id(&row["book"])
            {
                return Err(());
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
                || id(&item["book_id"]) != id(&row["book"])
            {
                return Err(());
            }
            let actual = entry(item).ok_or(())?;
            check["dirty"] = json!(field_changes(local, &actual));
            check["before"] = actual;
            check["remoteAt"] = item["updated_at"].clone();
            self.step("ack", check).await?;
        }
        Ok(())
    }
    pub(super) async fn send(&mut self) -> Result<(), ()> {
        let mut budget = Budget::default();
        let review = self.grant["scopes"]
            .as_array()
            .is_some_and(|v| v.iter().any(|s| s == "write:reviews"));
        for kind in ["entry", "session"] {
            let out = self.step("outbox", json!({"kind":kind})).await?;
            for row in out.as_array().ok_or(())? {
                if self.requests >= 399 {
                    break;
                }
                if self
                    .transmit(row, kind == "entry", &mut budget, review)
                    .await
                    .is_err()
                {
                    self.failed += 1;
                    if self.failed >= 5 {
                        return Err(());
                    }
                }
            }
        }
        Ok(())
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
