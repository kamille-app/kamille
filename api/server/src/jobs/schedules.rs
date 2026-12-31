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

pub fn native(name: &str) -> bool {
    static JOBS: std::sync::LazyLock<Vec<&str>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("maintenance.json")).expect("maintenance manifest")
    });
    JOBS.contains(&name)
}

pub async fn connect(name: &str, conn: &RedisConnectionOptions) -> bullmq::Result<Queue> {
    Queue::with_options(name, QueueOptions::new().connection(conn.clone())).await
}

/// Existing scheduled occurrences belong to the current consumer until an
/// explicit handoff. Never move a scheduler between queues during API startup.
pub async fn install(conn: &RedisConnectionOptions, media: bool) -> bullmq::Result<()> {
    let jobs: Vec<Definition> = serde_json::from_str(include_str!("registry.json"))?;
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
        for def in &jobs {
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
    let jobs: Vec<Definition> = serde_json::from_str(include_str!("registry.json")).unwrap();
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
