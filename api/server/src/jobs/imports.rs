//! The jobs of the imports, the queue and Hardcover. The jobs themselves know neither: they get
//! what they ask Hardcover as functions, and say what has to follow. Both are joined here.
mod books;
mod expired;
mod waiting;

use super::{
    books::add_covers,
    hardcover::for_imports::{self, Clues},
    push,
};
use books::{Batch, Failure, Kept, Turn, Wanted};
use bullmq::{
    Error, Job, Queue,
    types::{BackoffStrategy, RemoveOnFinish},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio::time::timeout;

/// Adds one job of an import. One that waited before it came here has an id, so that the queue
/// takes it once. While books are found, the database ends the import at the third failure of
/// Hardcover. The other tries are for when the database or the queue fails, which is not counted.
async fn add(
    q: &Queue,
    name: &str,
    data: Value,
    id: Option<String>,
    delay: Option<Duration>,
) -> Result<(), ()> {
    let job = q
        .add(name, data)
        .remove_on_complete(RemoveOnFinish::Count(48))
        .remove_on_fail(RemoveOnFinish::Count(200));
    let job = match name {
        "goodreads-match" => job.attempts(58).backoff(BackoffStrategy::Fixed(30000)),
        "goodreads-import" | "letterboxd-import" | "letterboxd-match" => {
            job.attempts(3).backoff(BackoffStrategy::Exponential(30000))
        }
        _ => return Err(()),
    };
    let job = match id {
        Some(id) => job.job_id(id),
        None => job,
    };
    let job = match delay {
        Some(delay) => job.delay(delay),
        None => job,
    };
    job.await.map(drop).map_err(|_| ())
}

/// One import that waits goes to the queue. A lost answer of Redis leaves its lease to expire,
/// and then it is added with the same id.
pub(super) async fn hand_over(db: &PgPool, q: &Queue) -> Result<bool, ()> {
    let Some(next) = waiting::next(db).await? else {
        return Ok(false);
    };
    let id = format!("import-start-{}", next.id);
    add(q, &next.job, next.data, Some(id), None).await?;
    waiting::handed_over(db, next.lease).await?;
    Ok(true)
}

/// Finds the books of an export, or adds them to the shelf, one batch at a time.
pub(super) async fn books(
    db: &PgPool,
    q: &Queue,
    push: &Queue,
    send: bool,
    job: &Job,
) -> bullmq::Result<Value> {
    let invalid = || Error::Unrecoverable("invalid reading import".into());
    let again = || Error::ProcessingError("reading import batch failed".into());
    let field = |name: &str| job.data()[name].as_str().map(str::trim);
    let user = field("userId").filter(|user| !user.is_empty());
    let user = user.ok_or_else(invalid)?;
    let import = field("importId").and_then(|id| id.parse().ok());
    let turn = Turn {
        db,
        user,
        import: import.ok_or_else(invalid)?,
        matching: job.name() == "goodreads-match",
        last: job.attempts_made().saturating_add(1) >= job.opts().attempts.unwrap_or(1),
        send,
    };
    let find = async |wanted: Vec<Wanted>| {
        let clues = wanted.into_iter().map(|book| Clues {
            goodreads: book.goodreads,
            isbn13: book.isbn13,
            isbn10: book.isbn10,
        });
        for_imports::find(db, user, &clues.collect::<Vec<_>>()).await
    };
    let keep = async |ids: Vec<i32>, parts| {
        let for_imports::Kept { merged, unchecked } =
            for_imports::keep(db, user, &ids, parts).await?;
        Ok(Kept { merged, unchecked })
    };
    let batch = turn
        .run(find, keep)
        .await
        .map_err(|failure| match failure {
            Failure::Invalid => invalid(),
            Failure::Again => again(),
        })?;
    match batch {
        Batch::Skipped => Ok(json!({"skipped":true})),
        Batch::More => {
            let data = json!({"userId":user,"importId":turn.import});
            // Hardcover allows one request a second.
            let pause = turn.matching.then_some(Duration::from_millis(1100));
            add(q, job.name(), data, None, pause)
                .await
                .map_err(|()| again())?;
            Ok(json!({"continued":true}))
        }
        Batch::Ended {
            failed,
            alert,
            covers,
        } => {
            if let Some(alert) = alert
                && push::alert(push, &alert).await.is_err()
            {
                tracing::warn!("Reading completion push unavailable")
            }
            if covers && add_covers(q, json!({"userId":user}), None).await.is_err() {
                tracing::warn!("Reading cover dispatch unavailable")
            }
            if failed {
                return Err(Error::Unrecoverable("reading import failed".into()));
            }
            Ok(json!({"finished":true}))
        }
    }
}

/// Ends the imports that stopped, and tells the people whose they are. An alert that the queue
/// does not take is only logged, because the notification is saved.
pub(super) async fn end_expired(db: &PgPool, push: &Queue, send: bool) -> Result<(), ()> {
    for item in expired::run(db, send).await? {
        if !matches!(
            timeout(Duration::from_secs(2), push::alert(push, &item)).await,
            Ok(Ok(()))
        ) {
            tracing::warn!("could not enqueue import notification");
        }
    }
    Ok(())
}
