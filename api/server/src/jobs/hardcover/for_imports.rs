//! What an import of books asks Hardcover. Each call is one turn of a person: it keeps the
//! pause between its requests, and waits until the new tokens that it got are saved. There is no
//! pause between two calls, so a job makes only one.
use super::{account::Session, facts, number, text};
use kamille_platform::database::scalar;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::{BTreeMap, BTreeSet};

/// What an export says of a book that Hardcover can know it by.
pub(in crate::jobs) struct Clues {
    pub goodreads: Option<String>,
    pub isbn13: Option<String>,
    pub isbn10: Option<String>,
}
impl Clues {
    /// By the name that the answers of Hardcover have for it.
    fn by(&self, column: &str) -> Option<&str> {
        match column {
            "external_id" => &self.goodreads,
            "isbn_13" => &self.isbn13,
            _ => &self.isbn10,
        }
        .as_deref()
    }
}
/// What became of the books that are kept in the catalogue.
#[derive(Default)]
pub(in crate::jobs) struct Kept {
    /// Those that Hardcover has merged into another one, and that one.
    pub merged: BTreeMap<i32, i32>,
    /// Those that Hardcover gave no answer for.
    pub unchecked: Vec<i32>,
}

fn id(v: &Value) -> Option<i32> {
    i32::try_from(number(v)?).ok().filter(|i| *i > 0)
}
fn survivor(v: &Value) -> Option<i32> {
    id(&v["book"]["canonical_id"])
        .or_else(|| id(&v["book"]["id"]))
        .or_else(|| id(&v["book_id"]))
}
fn rows<'a>(v: &'a Value, k: &str) -> Result<&'a [Value], ()> {
    v[k].as_array().map(Vec::as_slice).ok_or(())
}

/// The number of each book at Hardcover, in the same order.
pub(in crate::jobs) async fn find(
    db: &PgPool,
    user: &str,
    books: &[Clues],
) -> Result<Vec<Option<i32>>, ()> {
    let mut session = Session::new(db, user)?;
    let found = find_with(&mut session, books).await;
    session.saved().await;
    found
}
async fn find_with(session: &mut Session<'_>, books: &[Clues]) -> Result<Vec<Option<i32>>, ()> {
    let mut picked = vec![None; books.len()];
    for (column, query) in [
        ("external_id", include_str!("mapping.graphql")),
        ("isbn_13", include_str!("isbn13.graphql")),
        ("isbn_10", include_str!("isbn10.graphql")),
    ] {
        let keys = books
            .iter()
            .zip(&picked)
            .filter(|(_, picked)| picked.is_none())
            .filter_map(|(book, _)| book.by(column))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        if keys.is_empty() {
            continue;
        }
        let platform = if column == "external_id" {
            let data = session
                .query(include_str!("platform.graphql"), json!({}))
                .await
                .map_err(|_| ())?;
            let Some(platform) = rows(&data, "platforms")?
                .iter()
                .find(|v| text(&v["name"]).is_some_and(|s| s.eq_ignore_ascii_case("goodreads")))
                .and_then(|v| id(&v["id"]))
            else {
                continue;
            };
            Some(platform)
        } else {
            None
        };
        let mut found = BTreeMap::new();
        let mut work = keys.chunks(50).rev().collect::<Vec<_>>();
        while let Some(chunk) = work.pop() {
            let limit = 4 * chunk.len();
            let (collection, vars) = if let Some(p) = platform {
                (
                    "book_mappings",
                    json!({"platformId":p,"ids":chunk,"limit":limit}),
                )
            } else {
                ("editions", json!({"isbns":chunk,"limit":limit}))
            };
            let data = session.query(query, vars).await.map_err(|_| ())?;
            let results = rows(&data, collection)?;
            if results.len() >= limit && chunk.len() > 1 {
                let (left, right) = chunk.split_at(chunk.len().div_ceil(2));
                work.push(right);
                work.push(left);
                continue;
            }
            for result in results {
                if let (Some(k), Some(book)) = (text(&result[column]), survivor(result))
                    && chunk.contains(&k)
                {
                    found.entry(k.to_owned()).or_insert(book);
                }
            }
        }
        for (book, picked) in books.iter().zip(&mut picked) {
            *picked = picked.or_else(|| found.get(book.by(column)?).copied());
        }
    }
    Ok(picked)
}

/// Keeps what Hardcover says of these books in the catalogue. `parts` goes on without the
/// books that Hardcover gives no answer for. Otherwise the first failure ends it.
pub(in crate::jobs) async fn keep(
    db: &PgPool,
    user: &str,
    ids: &[i32],
    parts: bool,
) -> Result<Kept, ()> {
    let mut session = Session::new(db, user)?;
    let kept = keep_with(db, &mut session, ids, parts).await;
    session.saved().await;
    kept
}
async fn keep_with(
    db: &PgPool,
    session: &mut Session<'_>,
    ids: &[i32],
    parts: bool,
) -> Result<Kept, ()> {
    let Kept {
        mut merged,
        mut unchecked,
    } = Kept::default();
    for chunk in ids.chunks(50) {
        if details(db, session, chunk, &mut merged, true)
            .await
            .is_err()
        {
            if !parts {
                return Err(());
            }
            unchecked.extend_from_slice(chunk);
        }
    }
    let next = merged
        .values()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    for chunk in next.chunks(50) {
        if details(db, session, chunk, &mut merged, false)
            .await
            .is_err()
        {
            if !parts {
                return Err(());
            }
            unchecked.extend(
                merged
                    .iter()
                    .filter_map(|(a, b)| chunk.contains(b).then_some(*a)),
            );
        }
    }
    Ok(Kept { merged, unchecked })
}
async fn details(
    db: &PgPool,
    session: &mut Session<'_>,
    ids: &[i32],
    merged: &mut BTreeMap<i32, i32>,
    follow: bool,
) -> Result<(), ()> {
    let fetched = chrono::Utc::now().naive_utc();
    let data = session
        .query(
            include_str!("books.graphql"),
            json!({"ids":ids,"limit":ids.len()}),
        )
        .await
        .map_err(|_| ())?;
    for book in rows(&data, "books")? {
        let Some(key) = id(&book["id"]).filter(|key| ids.contains(key)) else {
            continue;
        };
        if let Some(target) = id(&book["canonical_id"]).filter(|i| *i != key) {
            if follow {
                merged.insert(key, target);
            }
            continue;
        }
        if let Some(record) = facts(book) {
            scalar::<bool>("SELECT public.kamille_worker_book_cache($1,true,$2)")
                .bind(record)
                .bind(fetched)
                .fetch_one(db)
                .await
                .map_err(|_| ())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_merges_win() {
        assert_eq!(
            survivor(&json!({"book_id":5,"book":{"canonical_id":"4","id":5}})),
            Some(4)
        );
        assert_eq!(survivor(&json!({"book_id":-1})), None);
    }
}
