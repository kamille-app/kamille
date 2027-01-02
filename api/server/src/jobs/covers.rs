//! A cursor walks a reader's books in stable order. Unavailable sources
//! wait until the scan finishes so they cannot starve later books.
use bullmq::{
    Queue,
    types::{BackoffStrategy, RemoveOnFinish},
};
use kamille_platform::cover_store::Covers;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

const BATCH: usize = 4;
const ATTEMPTS: u8 = 5;
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Retry {
    book_id: Uuid,
    failures: u8,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Cursor {
    user_id: String,
    after_book_id: Option<Uuid>,
    #[serde(default)]
    deferred: Vec<Retry>,
    #[serde(default)]
    retrying: bool,
}
#[derive(Deserialize)]
struct Book {
    id: Uuid,
    url: String,
}

async fn copy(
    db: &PgPool,
    store: &impl Covers,
    user: Option<&str>,
    book: &Book,
    ticket: Option<&Value>,
) -> Result<bool, ()> {
    let (mut meta, bytes) = store.cover(&book.url).await.ok_or(())?;
    if let Some(ticket) = ticket {
        meta["turn"] = ticket["turn"].clone();
        meta["stamp"] = ticket["stamp"].clone();
    }
    let Some((token, key)) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT * FROM public.kamille_worker_cover_reserve($1,$2,$3,$4)",
    )
    .bind(user)
    .bind(book.id)
    .bind(&book.url)
    .bind(&meta)
    .fetch_optional(db)
    .await
    .map_err(|_| ())?
    else {
        return Ok(false);
    };
    let variants = store
        .upload_cover(&key, meta["mime"].as_str().ok_or(())?, bytes)
        .await
        .ok_or(())?;
    sqlx::query_scalar("SELECT public.kamille_worker_cover_save($1,$2,$3,$4,$5)")
        .bind(user)
        .bind(book.id)
        .bind(&book.url)
        .bind(token)
        .bind(variants)
        .fetch_one(db)
        .await
        .map_err(|_| ())
}

// Shared catalogue copies have no account and never borrow a user's key space.
pub(super) async fn catalog(db: &PgPool, store: &impl Covers, daily: i32) -> Result<Value, ()> {
    let ticket =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_worker_catalog_claim('covers',$1)")
            .bind(daily)
            .fetch_one(db)
            .await
            .map_err(|_| ())?;
    if ticket.is_string() {
        return Ok(ticket);
    }
    let turn = ticket["turn"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or(())?;
    let book: Book = serde_json::from_value(ticket.clone()).map_err(|_| ())?;
    let result = tokio::time::timeout(
        Duration::from_secs(18),
        copy(db, store, None, &book, Some(&ticket)),
    )
    .await;
    // The storage client strips upstream error bodies. Treat an unknown
    // failure conservatively, including a possible provider refusal.
    let cooldown = if matches!(result, Ok(Ok(_))) {
        0
    } else {
        21600
    };
    sqlx::query_scalar::<_, bool>(
        "SELECT public.kamille_worker_catalog_finish('covers',$1,$2,NULL)",
    )
    .bind(turn)
    .bind(cooldown)
    .fetch_one(db)
    .await
    .map_err(|_| ())?;
    if cooldown > 0 {
        tracing::warn!("catalogue cover stream paused");
    }
    Ok(match result {
        Ok(Ok(saved)) => json!(i32::from(saved)),
        _ => json!("paused"),
    })
}

pub(super) async fn run(
    db: &PgPool,
    queue: &Queue,
    store: &impl Covers,
    data: &Value,
) -> bullmq::Result<Value> {
    let invalid = || bullmq::Error::Unrecoverable("invalid cover cursor".into());
    let mut cursor: Cursor = serde_json::from_value(data.clone()).map_err(|_| invalid())?;
    if cursor.user_id.is_empty() || cursor.user_id.len() > 160 || cursor.user_id.contains('\0') {
        return Err(invalid());
    }
    cursor
        .deferred
        .retain(|d| (1..ATTEMPTS).contains(&d.failures));
    let ids = cursor
        .deferred
        .iter()
        .map(|d| d.book_id)
        .collect::<Vec<_>>();
    let failed_job = || bullmq::Error::ProcessingError("cover scan unavailable".into());
    let Some(batch) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_covers($1,$2,$3,$4)")
            .bind(&cursor.user_id)
            .bind(cursor.after_book_id)
            .bind(ids)
            .bind(cursor.retrying)
            .fetch_one(db)
            .await
            .map_err(|_| failed_job())?
    else {
        return Ok(json!({"skipped":"account_deleted"}));
    };
    let books: Vec<Book> = serde_json::from_value(batch).map_err(|_| failed_job())?;
    let current = if cursor.retrying {
        cursor
            .deferred
            .drain(..cursor.deferred.len().min(BATCH))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let (mut copied, mut failed) = (0, 0);
    for book in &books {
        match tokio::time::timeout(
            Duration::from_secs(90),
            copy(db, store, Some(&cursor.user_id), book, None),
        )
        .await
        {
            Ok(Ok(true)) => copied += 1,
            Ok(Ok(false)) => {}
            _ => {
                failed += 1;
                let failures = current
                    .iter()
                    .find(|item| item.book_id == book.id)
                    .map_or(1, |item| item.failures + 1);
                if failures < ATTEMPTS {
                    cursor.deferred.push(Retry {
                        book_id: book.id,
                        failures,
                    })
                }
            }
        }
    }
    let remaining = if !cursor.retrying && books.len() == BATCH {
        cursor.after_book_id = books.last().map(|book| book.id);
        1
    } else {
        cursor.retrying = true;
        cursor.after_book_id = None;
        cursor.deferred.len()
    };
    if remaining > 0 {
        let delay = if cursor.retrying { 60 } else { 0 };
        queue
            .add("hardcover-covers", json!(cursor))
            .delay(Duration::from_secs(delay))
            .attempts(3)
            .backoff(BackoffStrategy::Exponential(30000))
            .remove_on_complete(RemoveOnFinish::Count(48))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await
            .map_err(|_| failed_job())?;
    }
    Ok(json!({"copied":copied,"failed":failed,"remaining":remaining}))
}

pub(super) async fn for_shelf(db: &PgPool, store: &impl Covers, user: &str, id: Uuid, url: String) {
    let _ = copy(db, store, Some(user), &Book { id, url }, None).await;
}
