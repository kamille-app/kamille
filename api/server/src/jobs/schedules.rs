use bullmq::{
    JobOptions, Queue, QueueOptions,
    job_scheduler::RepeatOptions,
    options::RedisConnectionOptions,
    types::{BackoffStrategy, RemoveOnFinish},
};
use serde::Deserialize;

pub const MAINTENANCE: &str = "kamille-maintenance";
// A complete downtime cutover can retain BullMQ keys, job ids and
// scheduler occurrences, provided the old consumer has already drained.
pub fn standalone() -> bool {
    std::env::var("KAMILLE_STANDALONE").as_deref() == Ok("1")
}
// A split deployment can have a separate picture consumer. Only standalone
// mode owns both the API's picture capability and the entire worker fleet.
pub fn pictures_disabled() -> bool {
    standalone() && std::env::var("KAMILLE_RUST_PICTURES").as_deref() == Ok("0")
}

pub fn primary() -> &'static str {
    if standalone() { "kamille" } else { MAINTENANCE }
}

async fn require_idle(conn: &RedisConnectionOptions, name: &str) -> bullmq::Result<()> {
    let q = connect(name, conn).await?;
    let c = q.get_job_counts().await?;
    let empty = c.waiting + c.active + c.delayed + c.prioritized + c.waiting_children + c.paused
        == 0
        && q.get_job_schedulers(0, 0, true).await?.is_empty();
    q.close().await;
    if !empty {
        return Err(bullmq::Error::InvalidConfig(
            "unattended queue has pending work".into(),
        ));
    }
    Ok(())
}

pub const QUEUES: [&str; 5] = [
    "kamille",
    "kamille-pictures",
    "kamille-push",
    "kamille-media",
    MAINTENANCE,
];
#[derive(Deserialize)]
struct Definition {
    name: String,
    queue: String,
    schedule: Option<Schedule>,
}
#[derive(Deserialize)]
struct Schedule {
    id: String,
    pattern: String,
    attempts: u32,
    completed: usize,
    failed: usize,
}

fn definitions() -> &'static [Definition] {
    static JOBS: std::sync::LazyLock<Vec<Definition>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("registry.json")).expect("the list of jobs")
    });
    &JOBS
}

/// Whether the maintenance worker runs this job on a schedule.
pub fn native(name: &str) -> bool {
    let mut jobs = definitions().iter();
    jobs.any(|job| job.name == name && job.queue == "kamille" && job.schedule.is_some())
}

/// The name of a job as the list has it. One from a queue can be anything.
pub(super) fn listed(name: &str) -> Option<&'static str> {
    let mut jobs = definitions().iter().map(|job| job.name.as_str());
    jobs.find(|listed| *listed == name)
}

pub async fn connect(name: &str, conn: &RedisConnectionOptions) -> bullmq::Result<Queue> {
    Queue::with_options(name, QueueOptions::new().connection(conn.clone())).await
}

/// Existing scheduled occurrences belong to the current consumer until an
/// explicit handoff. Never move a scheduler between queues during API startup.
pub async fn install(conn: &RedisConnectionOptions, media: bool) -> bullmq::Result<()> {
    let jobs = definitions();
    let solo = standalone();
    if solo {
        require_idle(conn, MAINTENANCE).await?;
        if std::env::var("KAMILLE_RUST_PUSH").as_deref() == Ok("0") {
            require_idle(conn, "kamille-push").await?;
        }
    }
    // A BullMQ scheduler advances when a worker takes its occurrence. Leave
    // any prior occurrence intact for re-enable and never install one when off.
    for name in scheduled_queues(solo, media, !pictures_disabled()) {
        let q = connect(name, conn).await?;
        if name == primary() {
            q.set_global_concurrency(1).await?;
        }
        for def in jobs {
            let Some(s) = &def.schedule else { continue };
            if !solo && native(&def.name) && name == def.queue {
                if q.get_job_scheduler(&s.id).await?.is_some() {
                    return Err(bullmq::Error::InvalidConfig(
                        "retire legacy maintenance schedules first".into(),
                    ));
                }
                continue;
            }
            let target = if native(&def.name) {
                primary()
            } else {
                &def.queue
            };
            if name != target {
                continue;
            }
            if let Some(old) = q.get_job_scheduler(&s.id).await? {
                let opts = old.opts.unwrap_or_default();
                if old.name != def.name
                    || old.limit.is_some()
                    || old.end_date.is_some()
                    || old.every.is_some()
                    || old.next.is_none()
                    || old.data.is_some_and(|data| data != serde_json::json!({}))
                    || opts["attempts"].as_u64().unwrap_or(1) != u64::from(s.attempts)
                    || opts["removeOnComplete"] != s.completed
                    || opts["removeOnFail"] != s.failed
                    || opts["backoff"] != serde_json::json!({"type":"exponential","delay":30000})
                    || old.pattern.as_deref() != Some(&s.pattern)
                    || old.tz.as_deref() != Some("UTC")
                {
                    return Err(bullmq::Error::InvalidConfig(
                        "existing schedule differs".into(),
                    ));
                }
                continue;
            }
            let repeat = RepeatOptions {
                pattern: Some(s.pattern.clone()),
                tz: Some("UTC".into()),
                ..Default::default()
            };
            let opts = JobOptions::new()
                .attempts(s.attempts)
                .backoff(BackoffStrategy::Exponential(30000))
                .remove_on_complete(RemoveOnFinish::Count(s.completed))
                .remove_on_fail(RemoveOnFinish::Count(s.failed));
            q.upsert_job_scheduler(
                &s.id,
                repeat,
                Some(&def.name),
                Some(serde_json::json!({})),
                Some(opts),
            )
            .await?
            .ok_or_else(|| bullmq::Error::InvalidConfig("no next occurrence".into()))?;
        }
        q.close().await;
    }
    Ok(())
}

fn scheduled_queues(solo: bool, media: bool, pictures: bool) -> impl Iterator<Item = &'static str> {
    QUEUES.into_iter().filter(move |name| match *name {
        MAINTENANCE => !solo,
        "kamille-push" => false,
        "kamille-media" => media,
        "kamille-pictures" => pictures,
        _ => true,
    })
}

#[test]
fn picture_opt_out_only_skips_the_dedicated_queue() {
    let jobs = definitions();
    let removed: Vec<_> = jobs
        .iter()
        .filter(|job| job.queue == "kamille-pictures")
        .map(|job| job.name.as_str())
        .collect();
    assert_eq!(removed, ["food-pictures"]);
    for media in [true, false] {
        let mut expected = vec!["kamille"];
        if media {
            expected.push("kamille-media");
        }
        assert_eq!(
            scheduled_queues(true, media, false).collect::<Vec<_>>(),
            expected
        );
        assert!(scheduled_queues(true, media, true).any(|name| name == "kamille-pictures"));
    }
}

/// Name, queue and, for a scheduled job, its pattern (UTC) and number of attempts.
#[cfg(test)]
type Listed = (&'static str, &'static str, Option<(&'static str, u32)>);

/// Every background job, in the order of `registry.json`. Adding, moving or removing one changes this list too, and
/// with it the rehearsal of every job.
#[cfg(test)]
#[rustfmt::skip]
pub(super) const JOBS: &[Listed] = &[
    // The server itself, or several features
    ("summary-emails", "kamille", Some(("0 * * * *", 3))),
    ("media-catalog-warm", "kamille-media", Some(("23 * * * * *", 1))),
    ("notification-prune", "kamille", Some(("23 4 * * *", 1))),
    ("sync-run-prune", "kamille", Some(("29 4 * * *", 1))),
    ("expired-row-prune", "kamille", Some(("47 4 * * *", 1))),
    ("idempotency-key-prune", "kamille", Some(("35 4 * * *", 1))),
    ("storage-erasure", "kamille", Some(("4-59/10 * * * *", 1))),
    ("push-alert", "kamille-push", None),
    ("push-badge", "kamille-push", None),

    // music
    ("spotify-poll", "kamille", Some(("*/30 * * * *", 1))),
    ("spotify-cleanup", "kamille", Some(("17 3 * * *", 3))),

    // connections

    // books
    ("hardcover-poll", "kamille", Some(("7,22,37,52 * * * *", 1))),
    ("hardcover-covers", "kamille", None),
    ("hardcover-push", "kamille", None),
    ("hardcover-catalog", "kamille", None),

    // watching
    ("tmdb-catalog-refresh", "kamille", Some(("41 4 * * *", 1))),

    // imports
    ("goodreads-match", "kamille", None),
    ("goodreads-import", "kamille", None),
    ("letterboxd-match", "kamille", None),
    ("letterboxd-import", "kamille", None),

    // social

    // health
    ("whoop-poll", "kamille", Some(("20,50 * * * *", 1))),
    ("google-calendar-poll", "kamille", Some(("3,18,33,48 * * * *", 1))),
    ("apple-health-erasure", "kamille", Some(("* * * * *", 1))),
    ("weather-finalize", "kamille", Some(("26 * * * *", 1))),

    // fitness
    ("hevy-poll", "kamille", Some(("10,40 * * * *", 1))),
    ("hevy-export", "kamille", None),
    ("strava-poll", "kamille", Some(("5 * * * *", 1))),

    // nutrition
    ("check-in-notify", "kamille", Some(("13 * * * *", 1))),
    ("check-in-alert", "kamille", None),
    ("food-pictures", "kamille-pictures", Some(("10,40 * * * * *", 1))),

    // productivity
    ("todoist-poll", "kamille", Some(("2,17,32,47 * * * *", 1))),
    ("todoist-push", "kamille", None),
    ("github-poll", "kamille", Some(("27 * * * *", 1))),
    ("github-sync", "kamille", None),

    // identity
];

#[test]
fn every_job_queue_and_schedule_is_listed() {
    let jobs = definitions();
    let found: Vec<_> = jobs
        .iter()
        .map(|job| {
            let schedule = job.schedule.as_ref();
            let schedule = schedule.map(|s| (s.pattern.as_str(), s.attempts));
            (job.name.as_str(), job.queue.as_str(), schedule)
        })
        .collect();
    assert_eq!(found, JOBS);
    assert_eq!(
        QUEUES,
        [
            "kamille",
            "kamille-pictures",
            "kamille-push",
            "kamille-media",
            "kamille-maintenance"
        ]
    );
    let ids: std::collections::BTreeSet<_> = jobs
        .iter()
        .filter_map(|job| Some(&job.schedule.as_ref()?.id))
        .collect();
    assert_eq!(
        ids.len(),
        JOBS.iter().filter(|(_, _, at)| at.is_some()).count()
    );
    for &(name, queue, at) in JOBS {
        assert!(QUEUES.contains(&queue), "{name} has no queue");
        // The worker of the primary queue refuses a scheduled job outside this set.
        assert_eq!(native(name), queue == "kamille" && at.is_some(), "{name}");
    }
}
