//! Short database leases. Never hold an open SQL transaction during a Redis write.
use super::{connect_database, schedules};
use bullmq::{
    Queue,
    options::{DeduplicationOptions, RedisConnectionOptions},
    types::{BackoffStrategy, RemoveOnFinish},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{future::Future, time::Duration};
use tokio::{sync::oneshot, task::JoinHandle};
use uuid::Uuid;

pub(super) struct Pump {
    shutdown: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl Pump {
    pub(super) fn health(&self) -> Box<dyn Fn() -> bool + Send + Sync> {
        let task = self.task.abort_handle();
        Box::new(move || !task.is_finished())
    }
    // Match the disabled sender in the previous queueFor implementation.
    // Acknowledge a badge invalidation without creating a push job.
    pub(super) fn disabled_badges(db: PgPool) -> Self {
        Self::new("badges", 2000, move || {
            let db = db.clone();
            async move { drain_badges(&db, None).await }
        })
    }

    fn new<F: Fn() -> Fut + Send + 'static, Fut: Future<Output = Result<bool, ()>> + Send>(
        name: &'static str,
        idle_ms: u64,
        run: F,
    ) -> Self {
        let (shutdown, mut stop) = oneshot::channel();
        let task = tokio::spawn(async move {
            loop {
                let delay = match run().await {
                    Ok(true) => 50,
                    Ok(false) => idle_ms,
                    Err(()) => {
                        tracing::warn!(name, "could not drain worker effects");
                        15000
                    }
                };
                tokio::select! {
                    _ = &mut stop => break,
                    _ = tokio::time::sleep(Duration::from_millis(delay))=>{}
                }
            }
        });
        Self { shutdown, task }
    }
    pub(super) async fn stop(mut self) {
        let _ = self.shutdown.send(());
        if tokio::time::timeout(Duration::from_secs(20), &mut self.task)
            .await
            .is_err()
        {
            self.task.abort();
            let _ = self.task.await;
        }
    }
    pub(super) fn shelf(db: PgPool, q: std::sync::Arc<Queue>) -> Self {
        Self::new("hardcover-sync", 500, move || {
            let db = db.clone();
            let q = q.clone();
            async move { super::hardcover::library::drain(&db, &q).await }
        })
    }
    pub(super) fn github(db: PgPool, q: std::sync::Arc<Queue>) -> Self {
        Self::new("github-sync", 500, move || {
            let db = db.clone();
            let q = q.clone();
            async move { super::github::manual(&db, &q).await }
        })
    }
    pub(super) fn github_grants(db: PgPool) -> Self {
        Self::new("github-grants", 500, move || {
            let db = db.clone();
            async move { super::github::drain(&db).await }
        })
    }
    pub(super) fn refresh_strava(
        db: PgPool,
        store: std::sync::Arc<impl kamille_platform::files::Store>,
    ) -> Self {
        Self::new("strava-refresh", 500, move || {
            let db = db.clone();
            let store = store.clone();
            async move { super::strava::refresh(&db, store.as_ref()).await }
        })
    }
    pub(super) fn strava(
        db: PgPool,
        store: std::sync::Arc<impl kamille_platform::files::Store>,
    ) -> Self {
        Self::new("strava-sync", 500, move || {
            let db = db.clone();
            let store = store.clone();
            async move { super::strava::drain(&db, store.as_ref()).await }
        })
    }
    pub(super) fn todoist(db: PgPool) -> Self {
        Self::new("todoist-sync", 500, move || {
            let db = db.clone();
            async move { super::todoist::drain(&db).await }
        })
    }
    pub(super) fn spotify(db: PgPool) -> Self {
        Self::new("spotify-sync", 500, move || {
            let db = db.clone();
            async move { kamille_music::drain(&db).await }
        })
    }
    pub(super) fn library_connection(db: PgPool) -> Self {
        Self::new("library-connection", 500, move || {
            let db = db.clone();
            async move { super::library_connection::drain(&db, exchange, revoke).await }
        })
    }
    pub(super) fn spotify_account(db: PgPool) -> Self {
        Self::new("spotify-account", 500, move || {
            let db = db.clone();
            async move { kamille_music::drain_link(&db).await }
        })
    }
    pub(super) fn strava_account(db: PgPool) -> Self {
        Self::new("strava-account", 500, move || {
            let db = db.clone();
            async move { super::strava::connection::drain(&db).await }
        })
    }
    pub(super) fn hevy_account(db: PgPool) -> Self {
        Self::new("hevy-account", 500, move || {
            let db = db.clone();
            async move { super::hevy::connection::drain(&db).await }
        })
    }
    pub(super) fn hevy(db: PgPool) -> Self {
        Self::new("hevy-sync", 500, move || {
            let db = db.clone();
            async move { super::hevy::import::drain(&db).await }
        })
    }
    pub(super) fn whoop(db: PgPool, link: bool) -> Self {
        Self::new(
            if link { "whoop-link" } else { "whoop-sync" },
            500,
            move || {
                let db = db.clone();
                async move { super::whoop::drain(&db, link).await }
            },
        )
    }
    pub(super) fn mail(db: PgPool) -> Self {
        Self::new("summary-mail", 500, move || {
            let db = db.clone();
            async move { super::summaries::drain(&db).await }
        })
    }
    pub(super) fn calendar_grants(db: PgPool, reader: PgPool) -> Self {
        Self::new("calendar-grants", 500, move || {
            let (db, reader) = (db.clone(), reader.clone());
            async move { super::calendar::connection::drain(&db, &reader).await }
        })
    }
    pub(super) fn calendar(db: PgPool) -> Self {
        Self::new("calendar-sync", 500, move || {
            let db = db.clone();
            async move { super::calendar::request(&db).await }
        })
    }
    pub(super) fn watchlist(db: PgPool) -> Self {
        Self::new("watchlist", 2000, move || {
            let db = db.clone();
            async move { super::tmdb::daily::watchlist(&db).await }
        })
    }
    pub(super) fn links(db: PgPool) -> Self {
        Self::new("exercise-links", 2000, move || {
            let db = db.clone();
            async move { super::exercise_link::drain(&db).await.map_err(|_| ()) }
        })
    }
    pub(super) fn social(db: PgPool, push: std::sync::Arc<Queue>, enabled: bool) -> Self {
        Self::new("social", 2000, move || {
            let db = db.clone();
            let push = push.clone();
            async move { super::social::drain(&db, &push, enabled).await }
        })
    }
    pub(super) fn cleanup(db: PgPool) -> Self {
        Self::new("operations", 30000, move || {
            let db = db.clone();
            async move {
                sqlx::query_scalar::<_, i32>("SELECT public.kamille_worker_expire_operations()")
                    .fetch_one(&db)
                    .await
                    .map(|count| count == 500)
                    .map_err(|_| ())
            }
        })
    }
    pub(super) fn badges(db: PgPool, queue: Queue) -> Self {
        let q = std::sync::Arc::new(queue);
        Self::new("badges", 2000, move || {
            let db = db.clone();
            let q = q.clone();
            async move { drain_badges(&db, Some(&q)).await }
        })
    }
}

/// Each service is asked by the feature that it belongs to.
async fn exchange(service: String, data: Value) -> Option<Value> {
    match service.as_str() {
        "hardcover" => super::hardcover::connection::exchange(&data).await,
        "todoist" => super::todoist::connection::exchange(&data).await,
        _ => None,
    }
}
async fn revoke(service: String, access: String) -> Option<()> {
    match service.as_str() {
        "hardcover" => super::hardcover::connection::revoke(&access).await,
        "todoist" => super::todoist::connection::revoke(&access).await,
        _ => None,
    }
}

async fn deliver(q: &Queue, devices: &[Uuid]) -> Result<(), ()> {
    for device in devices {
        q.add("push-badge", json!({"deviceId":device}))
            .delay(Duration::from_secs(15))
            .deduplication(DeduplicationOptions {
                id: format!("push-badge:{device}"),
                ttl: Some(15000),
                ..Default::default()
            })
            .attempts(6)
            .backoff(BackoffStrategy::Custom("asked".into()))
            .remove_on_complete(RemoveOnFinish::Count(100))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await
            .map_err(|_| ())?;
    }
    Ok(())
}

async fn drain_badges(db: &PgPool, q: Option<&Queue>) -> Result<bool, ()> {
    let claims = sqlx::query_as::<_, (String, Uuid, Vec<Uuid>)>(
        "SELECT * FROM public.kamille_worker_badges()",
    )
    .fetch_all(db)
    .await
    .map_err(|_| ())?;
    let more = claims.len() == 8;
    for (user, version, devices) in claims {
        // On partial delivery leave the lease to expire. A retry within
        // the debounce window coalesces with the previous phone's job.
        if let Some(q) = q {
            tokio::time::timeout(Duration::from_secs(2), deliver(q, &devices))
                .await
                .map_err(|_| ())??;
        }
        sqlx::query("SELECT public.kamille_worker_ack_badge($1,$2)")
            .bind(user)
            .bind(version)
            .execute(db)
            .await
            .map_err(|_| ())?;
    }
    Ok(more)
}

/// Exercise only the producer, without credentials for any external sender.
#[doc(hidden)]
pub async fn badge_probe(
    database: &str,
    conn: &RedisConnectionOptions,
) -> Result<(), &'static str> {
    let db = connect_database(database, true).await?;
    let queue = schedules::connect("kamille-push", conn)
        .await
        .map_err(|_| "probe queue")?;
    drain_badges(&db, Some(&queue))
        .await
        .map_err(|_| "badge delivery failed")?;
    queue.close().await;
    db.close().await;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Dispatch {
    actor: String,
    kind: String,
    version: Uuid,
    target: Option<Uuid>,
    ticket: Option<Uuid>,
    eligible: bool,
}

type RecentlyOpened = std::sync::Mutex<std::collections::HashMap<String, tokio::time::Instant>>;

impl Pump {
    pub(super) fn dispatch(
        db: PgPool,
        q: std::sync::Arc<Queue>,
        native: std::sync::Arc<Queue>,
    ) -> Self {
        let opened = std::sync::Arc::new(RecentlyOpened::default());
        Self::new("provider submissions", 2000, move || {
            let (db, q, opened, native) = (db.clone(), q.clone(), opened.clone(), native.clone());
            async move {
                let batch =
                    sqlx::query_as::<_, Dispatch>("SELECT * FROM public.kamille_worker_dispatch()")
                        .fetch_all(&db)
                        .await
                        .map_err(|_| ())?;
                let mut tasks = tokio::task::JoinSet::new();
                let mut counts = [0usize; 4];
                for job in batch {
                    counts[match job.kind.as_str() {
                        "hevy" => 0,
                        "github-sync" => 1,
                        "hardcover-push" => 2,
                        _ => 3,
                    }] += 1;
                    let target = if (job.kind == "github-sync" && super::github::enabled())
                        // books
                        || (job.kind == "hardcover-push" && super::hardcover::library::enabled())
                        // productivity
                        || (matches!(
                            job.kind.as_str(),
                            "todoist-hook" | "todoist-open" | "todoist-push"
                        ) && super::todoist::enabled())
                        // fitness
                        || (job.kind == "hevy" && super::hevy::enabled())
                    {
                        &native
                    } else {
                        &q
                    };
                    let (db, q, opened) = (db.clone(), target.clone(), opened.clone());
                    tasks.spawn(async move {
                        if job.eligible {
                            tokio::time::timeout(Duration::from_secs(3), job.submit(&q, &opened))
                                .await
                                .map_err(|_| ())??;
                        }
                        sqlx::query("SELECT public.kamille_worker_dispatched($1,$2,$3,$4)")
                            .bind(job.actor)
                            .bind(job.kind)
                            .bind(job.version)
                            .bind(job.ticket)
                            .execute(&db)
                            .await
                            .map_err(|_| ())?;
                        Ok::<_, ()>(())
                    });
                }
                let mut failed = false;
                while let Some(result) = tasks.join_next().await {
                    failed |= !matches!(result, Ok(Ok(())));
                }
                if failed {
                    return Err(());
                }
                Ok(counts[..3].contains(&4) || counts[3] == 8)
            }
        })
    }
}

/// Wake up the exporter after enabling workout sharing. This command has
/// no activity ID. The next poll also drains pending exports if Redis is down.
pub async fn hevy_drain(user: &str, url: &str) -> Result<(), &'static str> {
    tokio::time::timeout(Duration::from_millis(700), async {
        let conn = RedisConnectionOptions::new().url(url.to_owned());
        let q = schedules::connect(
            if super::hevy::enabled() {
                schedules::primary()
            } else {
                "kamille"
            },
            &conn,
        )
        .await?;
        q.add("hevy-export", json!({"userId": user}))
            .attempts(1)
            .backoff(BackoffStrategy::Exponential(30000))
            .remove_on_complete(RemoveOnFinish::Count(48))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await
    })
    .await
    .map_err(|_| "queue timed out")?
    .map(|_| ())
    .map_err(|_| "queue unavailable")
}

impl Dispatch {
    async fn submit(&self, q: &Queue, opened: &RecentlyOpened) -> Result<(), ()> {
        let user = &self.actor;
        let mut data = json!({"userId":user});
        let open = self.kind == "todoist-open";
        let mut dedup = None;
        let mut delay = 0;
        let name = match self.kind.as_str() {
            "hevy" => {
                data["activityId"] = json!(self.target.ok_or(())?);
                "hevy-export"
            }
            "github-sync" => {
                dedup = Some(DeduplicationOptions {
                    id: format!("github-sync:{user}"),
                    replace: Some(true),
                    keep_last_if_active: Some(true),
                    ..Default::default()
                });
                "github-sync"
            }
            "hardcover-push" => {
                delay = 15000;
                dedup = Some(DeduplicationOptions {
                    id: format!("hardcover-push:{user}"),
                    ttl: Some(15000),
                    extend: Some(true),
                    replace: Some(true),
                    ..Default::default()
                });
                "hardcover-push"
            }
            "todoist-open" => {
                if opened
                    .lock()
                    .map_err(|_| ())?
                    .get(user)
                    .is_some_and(|at| at.elapsed() < Duration::from_secs(30))
                {
                    return Ok(());
                }
                data["trigger"] = json!("open");
                dedup = Some(DeduplicationOptions {
                    id: format!("todoist-open:{user}"),
                    ttl: Some(25000),
                    ..Default::default()
                });
                "todoist-push"
            }
            "todoist-hook" | "todoist-push" => {
                let prefix = if self.kind == "todoist-hook" {
                    data["trigger"] = json!("scheduled");
                    "todoist-webhook"
                } else {
                    "todoist-push"
                };
                delay = 1500;
                dedup = Some(DeduplicationOptions {
                    id: format!("{prefix}:{user}"),
                    replace: Some(true),
                    keep_last_if_active: Some(true),
                    ..Default::default()
                });
                "todoist-push"
            }
            _ => return Err(()),
        };
        let mut job = q
            .add(name, data)
            .attempts(1)
            .delay(Duration::from_millis(delay))
            .backoff(BackoffStrategy::Exponential(30000))
            .remove_on_complete(RemoveOnFinish::Count(48))
            .remove_on_fail(RemoveOnFinish::Count(200));
        if let Some(options) = dedup {
            job = job.deduplication(options)
        }
        job.await.map_err(|_| ())?;
        if open {
            let mut recent = opened.lock().map_err(|_| ())?;
            recent.retain(|_, t| t.elapsed() < Duration::from_secs(30));
            if recent.len() >= 2048
                && let Some(oldest) = recent
                    .iter()
                    .min_by_key(|(_, at)| **at)
                    .map(|(k, _)| k.clone())
            {
                recent.remove(&oldest);
            }
            recent.insert(user.clone(), tokio::time::Instant::now());
        }
        Ok(())
    }
}

impl Pump {
    pub(super) fn imports(db: PgPool, q: std::sync::Arc<Queue>) -> Self {
        Self::new("import dispatch", 1500, move || {
            let db = db.clone();
            let q = q.clone();
            async move {
                let books = super::hardcover::imports::enabled();
                // The import of films may move with watching.
                let films = super::tmdb::letterboxd::enabled();
                if !books && !films {
                    return Ok(false);
                }
                let next = |lease: Option<Uuid>| {
                    sqlx::query_scalar::<_, Option<Value>>(
                        "SELECT public.kamille_worker_import_dispatch($1,$2,$3)",
                    )
                    .bind(books)
                    .bind(films)
                    .bind(lease)
                    .fetch_one(&db)
                };
                let Some(mut ticket) = next(None).await.map_err(|_| ())? else {
                    return Ok(false);
                };
                let data = ticket["data"].take();
                let name = ticket["job"].as_str().ok_or(())?;
                let id = ticket["id"]
                    .as_str()
                    .ok_or(())?
                    .parse::<Uuid>()
                    .map_err(|_| ())?;
                let lease = ticket["lease"]
                    .as_str()
                    .ok_or(())?
                    .parse::<Uuid>()
                    .map_err(|_| ())?;
                // A lost Redis response leaves the lease to expire. Retrying
                // uses exactly the same ID, including after a process restart.
                let job = q
                    .add(name, data)
                    .job_id(format!("import-start-{id}"))
                    .remove_on_complete(RemoveOnFinish::Count(48))
                    .remove_on_fail(RemoveOnFinish::Count(200));
                match name {
                    "goodreads-match" => job.attempts(58).backoff(BackoffStrategy::Fixed(30000)),
                    "goodreads-import" | "letterboxd-import" | "letterboxd-match" => {
                        job.attempts(3).backoff(BackoffStrategy::Exponential(30000))
                    }
                    _ => return Err(()),
                }
                .await
                .map_err(|_| ())?;
                next(Some(lease)).await.map_err(|_| ())?;
                Ok(true)
            }
        })
    }
}
