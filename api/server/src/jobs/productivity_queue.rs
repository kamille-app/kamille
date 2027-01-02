//! What the jobs of GitHub and Todoist leave in the queue. Those jobs know no queue: they say
//! what follows, and it is added here.
use super::{
    github::{self, Next, Synced},
    schedules,
    todoist::{self, Pushed},
};
use bullmq::{
    Error, Job, Queue,
    options::{DeduplicationOptions, RedisConnectionOptions},
    types::{BackoffStrategy, RemoveOnFinish},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;

/// The hourly round: a sync for everybody who is due. One that the queue does not take makes the
/// round fail, and the others are added anyway.
pub(super) async fn github_round(db: &PgPool, conn: &RedisConnectionOptions) -> Result<Value, ()> {
    let round = github::round(db).await?;
    let (mut queued, mut failed) = (0, round.failed);
    if let Some(due) = round.due {
        let name = if github::enabled() {
            schedules::primary()
        } else {
            "kamille"
        };
        let q = schedules::connect(name, conn).await.map_err(|_| ())?;
        for user in due {
            match github_sync(&q, &user, None).await {
                Ok(()) => queued += 1,
                Err(_) => failed += 1,
            }
        }
        q.close().await;
    }
    if failed > 0 {
        return Err(());
    }
    let (busy, cleaned) = (round.busy, round.cleaned);
    Ok(json!({"checked":queued+busy,"queued":queued,"busy":busy,"cleaned":cleaned}))
}

/// Add a sync for this person. One that goes on with a history takes the place of any other.
async fn github_sync(q: &Queue, user: &str, later: Option<Duration>) -> bullmq::Result<()> {
    let follow = later.map(|_| true);
    q.add("github-sync", json!({"userId":user}))
        .attempts(1)
        .delay(later.unwrap_or_default())
        .backoff(BackoffStrategy::Exponential(30000))
        .remove_on_complete(RemoveOnFinish::Count(48))
        .remove_on_fail(RemoveOnFinish::Count(200))
        .deduplication(DeduplicationOptions {
            id: format!("github-sync:{user}"),
            replace: follow,
            keep_last_if_active: follow,
            ..Default::default()
        })
        .await
        .map(|_| ())
}

pub(super) async fn github_next(q: &Queue, next: Option<Next>) -> Result<(), ()> {
    match next {
        Some(next) => github_sync(q, &next.user, Some(next.later))
            .await
            .map_err(|_| ()),
        None => Ok(()),
    }
}

/// The job of the queue.
pub(super) async fn github_queued(db: &PgPool, q: &Queue, data: &Value) -> bullmq::Result<Value> {
    let Some(user) = data["userId"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
    else {
        return Err(Error::Unrecoverable("invalid GitHub sync".into()));
    };
    let failed = |()| Error::Unrecoverable("GitHub sync failed".into());
    Ok(match github::sync(db, Some(user)).await.map_err(failed)? {
        Synced::NotConfigured => json!({"skipped":"not_configured"}),
        Synced::Nobody => json!({"skipped":"unavailable"}),
        Synced::Done(stats, next) => {
            github_next(q, next).await.map_err(failed)?;
            stats
        }
    })
}

/// A sync that somebody asked for. `false` if nobody has.
pub(super) async fn github_by_hand(db: &PgPool, q: &Queue) -> Result<bool, ()> {
    let Synced::Done(_, next) = github::sync(db, None).await? else {
        return Ok(false);
    };
    github_next(q, next).await?;
    Ok(true)
}

/// The job of the queue for one person's changes, or for what is new in Todoist.
pub(super) async fn todoist_queued(db: &PgPool, q: &Queue, job: &Job) -> bullmq::Result<Value> {
    let now = chrono::Utc::now().timestamp_millis() as u64;
    let waited = Duration::from_millis(now.saturating_sub(job.timestamp()));
    let pushed = todoist::push(db, job.data(), waited)
        .await
        .map_err(|()| Error::Unrecoverable("Todoist sync failed".into()))?;
    let Pushed::Busy(again) = pushed else {
        return Ok(json!({"deferred":false}));
    };
    if let Some(data) = again {
        let prefix = if data["trigger"] == "scheduled" {
            "todoist-webhook-wait"
        } else {
            "todoist-push-wait"
        };
        let id = format!("{prefix}:{}", data["userId"].as_str().unwrap_or_default());
        q.add("todoist-push", data)
            .attempts(1)
            .delay(Duration::from_secs(2))
            .deduplication(DeduplicationOptions {
                id,
                replace: Some(true),
                keep_last_if_active: Some(true),
                ..Default::default()
            })
            .remove_on_complete(RemoveOnFinish::Count(48))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await?;
    }
    Ok(json!({"deferred":true}))
}
