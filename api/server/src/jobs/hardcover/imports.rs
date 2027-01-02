//! Goodreads and StoryGraph use the same staged preview and import protocol.
//! Queue entries contain only the owner and import IDs.
use super::{account::Session, facts, number, text};
use bullmq::{
    Job, Queue,
    types::{BackoffStrategy, RemoveOnFinish},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use uuid::Uuid;

pub(in crate::jobs) fn enabled() -> bool {
    std::env::var("KAMILLE_RUST_BOOK_IMPORTS").as_deref() == Ok("1")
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
async fn match_rows(session: &mut Session<'_>, packet: &Value) -> Result<Value, ()> {
    let mut picked = BTreeMap::new();
    let mut pending = Vec::new();
    for item in rows(packet, "items")? {
        if !item["invalidReason"].is_null() {
            continue;
        }
        let n = item["rowNumber"].as_i64().ok_or(())?;
        if let Some(book) = ["isbn13", "isbn10"]
            .iter()
            .find_map(|k| id(&packet["cached"][text(&item[k])?]))
        {
            picked.insert(n, book);
        } else {
            pending.push((n, item))
        }
    }
    for (key, column, query) in [
        ("bookId", "external_id", include_str!("mapping.graphql")),
        ("isbn13", "isbn_13", include_str!("isbn13.graphql")),
        ("isbn10", "isbn_10", include_str!("isbn10.graphql")),
    ] {
        let keys = pending
            .iter()
            .filter(|(n, _)| !picked.contains_key(n))
            .filter_map(|(_, item)| text(&item[key]))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        if keys.is_empty() {
            continue;
        }
        let platform = if key == "bookId" {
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
        for (n, item) in &pending {
            if let Some(book) = text(&item[key]).and_then(|k| found.get(k)) {
                picked.entry(*n).or_insert(*book);
            }
        }
    }
    Ok(json!(picked.into_iter().collect::<Vec<_>>()))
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
            sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_book_cache($1,true,$2)")
                .bind(record)
                .bind(fetched)
                .fetch_one(db)
                .await
                .map_err(|_| ())?;
        }
    }
    Ok(())
}
async fn load(
    db: &PgPool,
    session: &mut Session<'_>,
    packet: &Value,
    last: bool,
) -> Result<Value, ()> {
    let ids = rows(packet, "items")?
        .iter()
        .map(|v| id(v).ok_or(()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut merged = BTreeMap::new();
    let mut unchecked = Vec::new();
    for chunk in ids.chunks(50) {
        if details(db, session, chunk, &mut merged, true)
            .await
            .is_err()
        {
            if !last {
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
            if !last {
                return Err(());
            }
            unchecked.extend(
                merged
                    .iter()
                    .filter_map(|(a, b)| chunk.contains(b).then_some(*a)),
            );
        }
    }
    Ok(json!({"op":"import","merged":merged,"unchecked":unchecked}))
}

pub(in crate::jobs) async fn run(
    db: &PgPool,
    q: &Queue,
    push: &Queue,
    send: bool,
    job: &Job,
) -> bullmq::Result<Value> {
    let failed = || bullmq::Error::ProcessingError("reading import batch failed".into());
    let actor = text(&job.data()["userId"])
        .ok_or_else(|| bullmq::Error::Unrecoverable("invalid reading import".into()))?;
    let mut session = Session::new(db, actor).map_err(|_| failed())?;
    let result = batch(db, q, push, send, job, &mut session).await;
    session.saved().await;
    result
}
async fn batch(
    db: &PgPool,
    q: &Queue,
    push: &Queue,
    send: bool,
    job: &Job,
    session: &mut Session<'_>,
) -> bullmq::Result<Value> {
    let invalid = || bullmq::Error::Unrecoverable("invalid reading import".into());
    let failed = || bullmq::Error::ProcessingError("reading import batch failed".into());
    let actor = text(&job.data()["userId"]).ok_or_else(invalid)?;
    let import: Uuid = text(&job.data()["importId"])
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    let matching = job.name() == "goodreads-match";
    let last = job.attempts_made().saturating_add(1) >= job.opts().attempts.unwrap_or(1);
    let packet: Option<Value> =
        sqlx::query_scalar("SELECT public.kamille_worker_books_next($1,$2,$3)")
            .bind(actor)
            .bind(import)
            .bind(matching)
            .fetch_one(db)
            .await
            .map_err(|_| failed())?;
    let Some(packet) = packet else {
        return Ok(json!({"skipped":true}));
    };
    let cursor = packet["cursor"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(invalid)?;
    let apply = |data: Value| {
        sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_worker_books_apply($1,$2,$3,$4,$5)",
        )
        .bind(actor)
        .bind(import)
        .bind(cursor)
        .bind(data)
        .bind(send)
        .fetch_one(db)
    };
    let outcome = if matching {
        let result = async {
            let pairs = match_rows(session, &packet).await?;
            sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_books_match($1,$2,$3,$4)")
                .bind(actor)
                .bind(import)
                .bind(cursor)
                .bind(pairs)
                .fetch_one(db)
                .await
                .map_err(|_| ())
        }
        .await;
        match result {
            Ok(more) => json!({"more":more}),
            Err(()) => apply(json!({"op":"matching","final":last}))
                .await
                .map_err(|_| failed())?
                .unwrap_or_default(),
        }
    } else {
        let result = async {
            let data = load(db, session, &packet, last).await?;
            apply(data).await.map_err(|_| ())
        }
        .await;
        match result {
            Ok(v) => v.unwrap_or_default(),
            Err(()) if last => apply(json!({"op":"failed"}))
                .await
                .map_err(|_| failed())?
                .unwrap_or_default(),
            _ => return Err(failed()),
        }
    };
    if outcome["retry"] == true {
        return Err(failed());
    }
    if outcome["more"] == true {
        let data = json!({"userId":actor,"importId":import});
        let next = q
            .add(job.name(), data)
            .remove_on_complete(RemoveOnFinish::Count(48))
            .remove_on_fail(RemoveOnFinish::Count(200));
        let next = if matching {
            next.attempts(58)
                .backoff(BackoffStrategy::Fixed(30000))
                .delay(Duration::from_millis(1100))
        } else {
            next.attempts(3)
                .backoff(BackoffStrategy::Exponential(30000))
        };
        next.await.map_err(|_| failed())?;
        return Ok(json!({"continued":true}));
    }
    if outcome["alert"].is_object()
        && super::super::push::alert(push, &outcome["alert"])
            .await
            .is_err()
    {
        tracing::warn!("Reading completion push unavailable")
    }
    if outcome["covers"] == true
        && q.add("hardcover-covers", json!({"userId":actor}))
            .attempts(3)
            .backoff(BackoffStrategy::Exponential(30000))
            .remove_on_complete(RemoveOnFinish::Count(48))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await
            .is_err()
    {
        tracing::warn!("Reading cover dispatch unavailable")
    }
    if outcome["state"] == "failed" {
        return Err(bullmq::Error::Unrecoverable("reading import failed".into()));
    }
    Ok(json!({"finished":true}))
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
