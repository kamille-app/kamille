//! Goodreads and StoryGraph use the same staged preview and import protocol. This knows neither
//! the queue nor Hardcover: it gets two functions that ask Hardcover, and says what follows.
use kamille_shared::json::integer;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeMap;
use uuid::Uuid;

/// What a row of an export says of its book.
pub(super) struct Wanted {
    pub goodreads: Option<String>,
    pub isbn13: Option<String>,
    pub isbn10: Option<String>,
}
/// Which books were merged into which at Hardcover, and for which it gave no answer.
pub(super) struct Kept {
    pub merged: BTreeMap<i32, i32>,
    pub unchecked: Vec<i32>,
}
pub(super) enum Failure {
    /// The job fits no import.
    Invalid,
    /// Another try can work.
    Again,
}
/// What one job did, and what follows.
pub(super) enum Batch {
    /// There is nothing to do for this import.
    Skipped,
    /// More rows wait for a job like this one.
    More,
    Ended {
        /// The import failed for good.
        failed: bool,
        /// The phones of the person hear of it.
        alert: Option<Value>,
        /// New books can have covers.
        covers: bool,
    },
}
pub(super) struct Turn<'a> {
    pub db: &'a PgPool,
    pub user: &'a str,
    pub import: Uuid,
    /// Whether it finds the books, or else adds them to the shelf.
    pub matching: bool,
    /// No other try comes after this one.
    pub last: bool,
    /// Whether phones can hear of it.
    pub send: bool,
}

fn text(v: &Value) -> Option<String> {
    let text = v.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}
fn id(v: &Value) -> Option<i32> {
    i32::try_from(integer(v)?).ok().filter(|i| *i > 0)
}
fn items(packet: &Value) -> Result<&[Value], ()> {
    packet["items"].as_array().map(Vec::as_slice).ok_or(())
}

/// The rows of this batch with their books, as far as there is one.
async fn matched(
    packet: &Value,
    find: impl AsyncFnOnce(Vec<Wanted>) -> Result<Vec<Option<i32>>, ()>,
) -> Result<Value, ()> {
    let mut picked = BTreeMap::new();
    let (mut pending, mut wanted) = (vec![], vec![]);
    for item in items(packet)? {
        if !item["invalidReason"].is_null() {
            continue;
        }
        let n = item["rowNumber"].as_i64().ok_or(())?;
        let [isbn13, isbn10] = ["isbn13", "isbn10"].map(|key| text(&item[key]));
        let cached = |isbn: &Option<String>| id(&packet["cached"][isbn.as_deref()?]);
        if let Some(book) = cached(&isbn13).or_else(|| cached(&isbn10)) {
            picked.insert(n, book);
        } else {
            pending.push(n);
            wanted.push(Wanted {
                goodreads: text(&item["bookId"]),
                isbn13,
                isbn10,
            });
        }
    }
    for (n, book) in pending.into_iter().zip(find(wanted).await?) {
        if let Some(book) = book {
            picked.entry(n).or_insert(book);
        }
    }
    Ok(json!(picked.into_iter().collect::<Vec<_>>()))
}

impl Turn<'_> {
    async fn apply(&self, cursor: i32, data: Value) -> Result<Value, ()> {
        let done: Option<Value> =
            sqlx::query_scalar("SELECT public.kamille_worker_books_apply($1,$2,$3,$4,$5)")
                .bind(self.user)
                .bind(self.import)
                .bind(cursor)
                .bind(data)
                .bind(self.send)
                .fetch_one(self.db)
                .await
                .map_err(|_| ())?;
        // Another job has done this batch, or the import is gone.
        Ok(done.unwrap_or_default())
    }
    async fn save_matches(&self, cursor: i32, pairs: Value) -> Result<Value, ()> {
        let more: bool =
            sqlx::query_scalar("SELECT public.kamille_worker_books_match($1,$2,$3,$4)")
                .bind(self.user)
                .bind(self.import)
                .bind(cursor)
                .bind(pairs)
                .fetch_one(self.db)
                .await
                .map_err(|_| ())?;
        Ok(json!({"more":more}))
    }

    /// `find` gives the numbers of books at Hardcover, in the same order. `keep` keeps what
    /// Hardcover says of the books with these numbers, and with `true` goes on without those
    /// that it gets no answer for.
    pub(super) async fn run(
        &self,
        find: impl AsyncFnOnce(Vec<Wanted>) -> Result<Vec<Option<i32>>, ()>,
        keep: impl AsyncFnOnce(Vec<i32>, bool) -> Result<Kept, ()>,
    ) -> Result<Batch, Failure> {
        let again = |()| Failure::Again;
        let packet: Option<Value> =
            sqlx::query_scalar("SELECT public.kamille_worker_books_next($1,$2,$3)")
                .bind(self.user)
                .bind(self.import)
                .bind(self.matching)
                .fetch_one(self.db)
                .await
                .map_err(|_| Failure::Again)?;
        let Some(packet) = packet else {
            return Ok(Batch::Skipped);
        };
        let cursor = packet["cursor"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(Failure::Invalid)?;
        let done = if self.matching {
            let saved = async {
                self.save_matches(cursor, matched(&packet, find).await?)
                    .await
            };
            match saved.await {
                Ok(saved) => saved,
                Err(()) => {
                    let failed = json!({"op":"matching","final":self.last});
                    self.apply(cursor, failed).await.map_err(again)?
                }
            }
        } else {
            let added = async {
                let ids = items(&packet)?.iter().map(|v| id(v).ok_or(()));
                let kept = keep(ids.collect::<Result<_, _>>()?, self.last).await?;
                let data = json!({"op":"import","merged":kept.merged,"unchecked":kept.unchecked});
                self.apply(cursor, data).await
            };
            match added.await {
                Ok(added) => added,
                Err(()) if self.last => {
                    let failed = json!({"op":"failed"});
                    self.apply(cursor, failed).await.map_err(again)?
                }
                Err(()) => return Err(Failure::Again),
            }
        };
        if done["retry"] == true {
            return Err(Failure::Again);
        }
        if done["more"] == true {
            return Ok(Batch::More);
        }
        Ok(Batch::Ended {
            failed: done["state"] == "failed",
            alert: Some(done["alert"].clone()).filter(Value::is_object),
            covers: done["covers"] == true,
        })
    }
}
