//! Peer for api/parity/queue-interop.ts. Never read the deployed Redis URL.
use bullmq::{
    Job, JobOptions, Queue, QueueOptions, Worker, WorkerOptions, job_scheduler::RepeatOptions,
    options::RedisConnectionOptions, types::RemoveOnFinish,
};
use kamille_api::jobs::schedules;
use serde_json::json;
use std::{sync::Arc, time::Duration};
struct FixturePlans;
impl kamille_api::jobs::check_ins::Plans for FixturePlans {
    async fn refresh(
        &self,
        user: &str,
        _today: chrono::NaiveDate,
    ) -> Result<Option<(uuid::Uuid, chrono::NaiveDate)>, ()> {
        assert_eq!(user, "probe");
        Ok(Some((
            uuid::Uuid::from_u128(111),
            "2026-01-04".parse().unwrap(),
        )))
    }
}
/// Leaves the schedules as they are installed, but lets none of them run before
/// tomorrow. The rehearsal adds each job itself and expects to find all of the
/// prepared work, whatever the time is.
async fn postpone(conn: &RedisConnectionOptions) -> bullmq::Result<()> {
    let tomorrow = std::time::SystemTime::now() + Duration::from_secs(24 * 60 * 60);
    let tomorrow = tomorrow.duration_since(std::time::UNIX_EPOCH).unwrap();
    for name in schedules::QUEUES {
        let queue = schedules::connect(name, conn).await?;
        for old in queue.get_job_schedulers(0, -1, true).await? {
            let repeat = RepeatOptions {
                pattern: old.pattern,
                tz: old.tz,
                start_date: Some(tomorrow.as_millis() as u64),
                ..Default::default()
            };
            let options = serde_json::from_value(old.opts.unwrap())?;
            queue
                .upsert_job_scheduler(&old.key, repeat, Some(&old.name), old.data, Some(options))
                .await?;
            let next = queue.get_job_scheduler(&old.key).await?.unwrap().next;
            assert!(u128::from(next.unwrap()) >= tomorrow.as_millis());
        }
        queue.close().await;
    }
    Ok(())
}
#[tokio::main]
async fn main() -> bullmq::Result<()> {
    let port: u16 = std::env::var("PROBE_PORT").unwrap().parse().unwrap();
    let password = std::env::var("PROBE_PASSWORD")
        .unwrap()
        .parse::<uuid::Uuid>()
        .unwrap();
    if schedules::standalone() {
        let conn =
            RedisConnectionOptions::new().url(format!("redis://:{password}@127.0.0.1:{port}/1"));
        schedules::install(&conn, true).await?;
        return schedules::install(&conn, true).await;
    }
    let conn = RedisConnectionOptions::new().url(format!("redis://:{password}@127.0.0.1:{port}/0"));
    schedules::install(&conn, true).await?;
    schedules::install(&conn, true).await?;
    let maintenance = match std::env::var("PROBE_PG_PORT") {
        Ok(raw) => {
            let pg_port: u16 = raw.parse().unwrap();
            let pg_password = std::env::var("PROBE_PG_PASSWORD")
                .unwrap()
                .parse::<uuid::Uuid>()
                .unwrap();
            let db =
                format!("postgres://km_test_worker:{pg_password}@127.0.0.1:{pg_port}/postgres");
            let push_pw = std::env::var("PROBE_PUSH_PASSWORD")
                .unwrap()
                .parse::<uuid::Uuid>()
                .unwrap();
            let push_db = format!("postgres://km_test_push:{push_pw}@127.0.0.1:{pg_port}/postgres");
            kamille_api::jobs::effects::badge_probe(&push_db, &conn)
                .await
                .unwrap();
            postpone(&conn).await?;
            let redis = format!("redis://:{password}@127.0.0.1:{port}/0");
            kamille_api::jobs::effects::hevy_drain("probe", &redis)
                .await
                .unwrap();
            // Only a calendar disconnection reads through this login.
            let reader = sqlx::PgPool::connect_lazy(&db).unwrap();
            Some(
                kamille_api::jobs::launch(&db, &redis, true, FixtureStore, FixturePlans, reader)
                    .await
                    .unwrap(),
            )
        }
        Err(_) => None,
    };
    let producer = Queue::with_options(
        "kamille-test-rust",
        QueueOptions::new().connection(conn.clone()),
    )
    .await?;
    producer
        .add("hevy-export", json!({"generation":7}))
        .job_id("export-1")
        .delay(Duration::from_millis(250))
        .await?;
    producer
        .upsert_job_scheduler(
            "test-poll",
            RepeatOptions {
                pattern: Some("*/1 * * * * *".into()),
                tz: Some("UTC".into()),
                ..Default::default()
            },
            Some("test-poll"),
            Some(json!({})),
            Some(
                JobOptions::new()
                    .attempts(1)
                    .remove_on_complete(RemoveOnFinish::Count(5)),
            ),
        )
        .await?;
    let worker = Worker::with_options(
        "kamille-test-bun",
        |job: Job, _| async move {
            match job.name() {
                "push-alert" if job.attempts_made() == 0 => {
                    Err(bullmq::Error::ProcessingError("temporary".into()))
                }
                "failed" => Err(bullmq::Error::Unrecoverable("permanent".into())),
                "push-alert" | "push-badge" | "test-poll" => {
                    Ok(json!({"data":job.data(),"attempt":job.attempts_made()}))
                }
                _ => Err(bullmq::Error::Unrecoverable("unknown".into())),
            }
        },
        WorkerOptions::new()
            .connection(conn)
            .concurrency(1)
            .backoff_strategy(Arc::new(|_, kind, _, _| {
                let delay = if kind == "asked" { 250 } else { -1 };
                Box::pin(async move { delay })
            })),
    )
    .await?;
    tokio::task::spawn_blocking(|| std::io::stdin().read_line(&mut String::new()))
        .await
        .unwrap()
        .unwrap();
    worker.close(5000).await?;
    if let Some(m) = maintenance {
        m.stop().await;
    }
    producer.close().await;
    Ok(())
}

use kamille_platform::files::{Copies, Covers, MoveFailure, Store};
struct FixtureStore;
impl Covers for FixtureStore {
    async fn cover(&self, url: &str) -> Option<(serde_json::Value, Vec<u8>)> {
        assert!(
            url.starts_with("https://example.invalid/cover-")
                || url == "https://assets.hardcover.app/fixture.jpg"
        );
        if url.ends_with("2") {
            return None;
        }
        Some((
            json!({"bucket":"test","region":"here","httpBase":"https://example.invalid/","size":3,"mime":"image/jpeg"}),
            vec![1, 2, 3],
        ))
    }
    async fn upload_cover(
        &self,
        key: &str,
        mime: &str,
        bytes: Vec<u8>,
    ) -> Option<serde_json::Value> {
        assert!(
            (key.starts_with("users/probe/integration/") || key.starts_with("catalog/books/"))
                && key.ends_with(".jpg")
        );
        assert_eq!(mime, "image/jpeg");
        assert_eq!(bytes, [1, 2, 3]);
        Some(json!({"small":10,"medium":12}))
    }
}
impl Store for FixtureStore {
    fn bucket(&self) -> Option<String> {
        Some("test".into())
    }
    async fn erase(&self, key: &str) -> bool {
        match key {
            "gone" | "gone-small" | "forgotten" => true,
            "retry" => false,
            _ => panic!("unexpected erasure"),
        }
    }
    async fn copy(&self, source: &str, next: &str) -> Result<Copies, MoveFailure> {
        match (source, next) {
            ("old", "new.webp") => Ok(Copies {
                mime: "image/webp",
                sizes: [32, 8, 16],
            }),
            ("corrupt", "drop.webp") => Err(MoveFailure::Unreadable),
            ("later", "later.webp") => Err(MoveFailure::Retry),
            _ => panic!("unexpected move"),
        }
    }
}
