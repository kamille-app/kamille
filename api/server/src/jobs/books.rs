//! The jobs of books and the queue. The jobs themselves do not know it: they say what has to
//! follow, and this adds it.
use super::{
    Store, book_cache, covers,
    hardcover::library::{self, Asked, Ended, Follow, Push, Pushes},
};
use bullmq::{
    Queue,
    options::DeduplicationOptions,
    types::{BackoffStrategy, RemoveOnFinish},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;

/// While this key is there, no change here starts a sync of this person. Redis keeps it beside
/// the queue, so every replica sees it. Without it only the protection is lost, never a change.
fn hold(q: &Queue, user: &str) -> String {
    format!("{}:hardcover-hold:{user}", q.keys().base())
}
async fn held(q: &Queue, user: &str) -> Result<bool, ()> {
    redis::cmd("EXISTS")
        .arg(hold(q, user))
        .query_async(&mut q.connection().connection())
        .await
        .map_err(|_| ())
}
async fn note(q: &Queue, user: &str, pushes: Pushes) {
    let mut redis = q.connection().connection();
    let noted = match pushes {
        // A week, for an account that has no scheduled sync any more.
        Pushes::Wait => {
            redis::cmd("SET")
                .arg(hold(q, user))
                .arg(1)
                .arg("EX")
                .arg(7 * 86400)
                .query_async::<()>(&mut redis)
                .await
        }
        Pushes::Go => {
            redis::cmd("DEL")
                .arg(hold(q, user))
                .query_async(&mut redis)
                .await
        }
    };
    if noted.is_err() {
        tracing::warn!("Hardcover push hold unavailable")
    }
}

async fn add_push(q: &Queue, user: &str, attempt: u64) -> Result<(), ()> {
    let (prefix, delay) = if attempt == 0 {
        ("hardcover-push", 15000)
    } else {
        ("hardcover-push-wait", 30000)
    };
    q.add("hardcover-push", json!({"userId":user,"attempt":attempt}))
        .attempts(1)
        .deduplication(DeduplicationOptions {
            id: format!("{prefix}:{user}"),
            ttl: Some(delay),
            replace: Some(true),
            ..Default::default()
        })
        .delay(Duration::from_millis(delay))
        .remove_on_complete(RemoveOnFinish::Count(48))
        .remove_on_fail(RemoveOnFinish::Count(200))
        .await
        .map_err(|_| ())?;
    Ok(())
}
pub(super) async fn add_covers(
    q: &Queue,
    cursor: Value,
    delay: Option<Duration>,
) -> Result<(), ()> {
    let job = q
        .add("hardcover-covers", cursor)
        .attempts(3)
        .backoff(BackoffStrategy::Exponential(30000))
        .remove_on_complete(RemoveOnFinish::Count(48))
        .remove_on_fail(RemoveOnFinish::Count(200));
    let job = match delay {
        Some(delay) => job.delay(delay),
        None => job,
    };
    job.await.map_err(|_| ())?;
    Ok(())
}

/// What has to follow a sync. It fails only if the next push is lost.
async fn follow(q: &Queue, user: &str, follow: Follow) -> Result<(), ()> {
    if let Some(pushes) = follow.pushes {
        note(q, user, pushes).await;
    }
    if follow.covers && add_covers(q, json!({"userId":user}), None).await.is_err() {
        tracing::warn!("Reading cover dispatch unavailable")
    }
    if follow.push {
        add_push(q, user, 0).await?
    }
    Ok(())
}

pub(super) async fn push(db: &PgPool, q: &Queue, data: &Value) -> bullmq::Result<Value> {
    let failed = |()| bullmq::Error::Unrecoverable("Hardcover push failed".into());
    let user = data["userId"].as_str().map(str::trim);
    let user = user
        .filter(|user| !user.is_empty())
        .ok_or(())
        .map_err(failed)?;
    // The changes wait for the next scheduled sync.
    if held(q, user).await.map_err(failed)? {
        return Ok(json!({"held":true}));
    }
    match library::push(db, user).await.map_err(failed)? {
        Push::Skipped => Ok(json!({"skipped":true})),
        Push::Busy => {
            let n = data["attempt"].as_u64().unwrap_or(0);
            if n < 5 {
                add_push(q, user, n + 1).await.map_err(failed)?
            }
            Ok(json!({"deferred":true}))
        }
        Push::Ended(Ended {
            result,
            follow: then,
        }) => {
            follow(q, user, then).await.map_err(failed)?;
            result.map_err(failed)
        }
    }
}
/// One sync that a person asked for.
pub(super) async fn drain(db: &PgPool, q: &Queue) -> Result<bool, ()> {
    Ok(match library::asked(db).await? {
        Asked::Nobody => false,
        Asked::Nothing => true,
        Asked::Ended(user, ended) => {
            follow(q, &user, ended.follow).await?;
            ended.result?;
            true
        }
    })
}
pub(super) async fn poll(db: &PgPool, q: &Queue) -> Result<Value, ()> {
    library::poll(db, |user, then| async move { follow(q, &user, then).await }).await
}

pub(super) async fn covers(
    db: &PgPool,
    q: &Queue,
    store: &impl Store,
    data: &Value,
) -> bullmq::Result<Value> {
    let again = || bullmq::Error::ProcessingError("cover scan unavailable".into());
    let scan = covers::run(db, store, data)
        .await
        .map_err(|error| match error {
            covers::Failure::Cursor => bullmq::Error::Unrecoverable("invalid cover cursor".into()),
            covers::Failure::Again => again(),
        })?;
    if let Some((cursor, delay)) = scan.next {
        add_covers(q, cursor, Some(delay))
            .await
            .map_err(|()| again())?
    }
    Ok(scan.result)
}
pub(super) async fn catalogue(db: &PgPool, data: &Value) -> bullmq::Result<Value> {
    let again = |()| bullmq::Error::ProcessingError("catalogue storage unavailable".into());
    book_cache::run(db, data).await.map_err(again)
}
