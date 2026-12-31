//! Redis/BullMQ maintenance consumers. Never compete with the Bun consumer
//! of the mixed queue: BullMQ claims the job before it knows its name.
mod book_cache;
mod calendar;
pub mod catalogue;
pub mod check_ins;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod consumers;
mod covers;
pub mod effects;
mod exercise_link;
mod github;
mod hardcover;
mod hevy;
mod library_connection;
pub mod push;
pub mod schedules;
mod social;

pub async fn notify_devices(item: &Value) {
    if !item["devices"].as_array().is_some_and(|d| !d.is_empty())
        || !(env::var("KAMILLE_RUST_PUSH").as_deref() == Ok("1") || push::configured())
    {
        return;
    }
    let enqueue = async {
        let conn = RedisConnectionOptions::new().url(env::var("REDIS_URL").map_err(|_| ())?);
        let q = schedules::connect("kamille-push", &conn)
            .await
            .map_err(|_| ())?;
        social::alert(&q, item).await
    };
    if !matches!(
        tokio::time::timeout(Duration::from_secs(2), enqueue).await,
        Ok(Ok(()))
    ) {
        tracing::warn!("notification push enqueue failed");
    }
}

mod spotify;
pub mod storage;
mod strava;
mod summaries;
mod tmdb;
mod todoist;
#[cfg(feature = "queue-rehearsal")]
pub use todoist::rehearse_refresh;
mod whoop;

use bullmq::{Job, Worker, WorkerOptions, options::RedisConnectionOptions, worker::WorkerEvent};
use kamille_platform::settings;
use serde_json::{Value, json};
use sqlx::{
    ConnectOptions, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{env, str::FromStr, sync::Arc, time::Duration};
use tokio::task::JoinHandle;

/// The address of an outside service. Only a rehearsal has another one.
#[cfg(not(all(test, feature = "queue-rehearsal")))]
const fn service(address: &'static str) -> &'static str {
    address
}
#[cfg(all(test, feature = "queue-rehearsal"))]
use consumers::service;

const DAY: u64 = 86_400_000;
const EXPIRED: [&str; 7] = [
    "verification",
    "session",
    "muse_connector_tokens",
    "oauth_authorization_codes",
    "muse_nutrition_requests",
    "muse_activity_requests",
    "muse_measurement_requests",
];

async fn prune(db: &PgPool, rule: &str, batch: i64, limit: usize) -> Result<i64, sqlx::Error> {
    let mut total = 0;
    for _ in 0..limit {
        let n: i64 = sqlx::query_scalar("SELECT public.kamille_worker_prune($1)")
            .bind(rule)
            .fetch_one(db)
            .await?;
        total += n;
        if n < batch {
            break;
        }
    }
    Ok(total)
}

async fn history(conn: &RedisConnectionOptions) -> Result<Value, ()> {
    let mut completed = 0;
    let mut failed = 0;
    let mut errors = false;
    let oldest = format!(
        "{}-0",
        chrono::Utc::now().timestamp_millis() - 7 * DAY as i64
    );
    for name in schedules::QUEUES {
        let Ok(q) = schedules::connect(name, conn).await else {
            errors = true;
            continue;
        };
        let mut redis = q.connection().connection();
        let (done, fail, events) = tokio::join!(
            q.clean(7 * DAY, 200, "completed"),
            q.clean(30 * DAY, 200, "failed"),
            async {
                redis::cmd("XTRIM")
                    .arg(q.keys().events())
                    .arg("MINID")
                    .arg(&oldest)
                    .query_async::<i64>(&mut redis)
                    .await
            }
        );
        q.close().await;
        if let (Ok(done), Ok(fail), Ok(_)) = (done, fail, events) {
            completed += done.len();
            failed += fail.len()
        } else {
            errors = true;
        }
    }
    if errors {
        Err(())
    } else {
        Ok(json!({"completed":completed,"failed":failed}))
    }
}

async fn erase_health(db: &PgPool) -> Result<Value, ()> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut samples = 0_i64;
    let mut connections = 0_i64;
    let mut failed = false;
    loop {
        let done = if tokio::time::Instant::now() >= deadline {
            false
        } else if let Some((rows, erased, error)) = sqlx::query_as::<_, (i32, i32, bool)>(
            "SELECT samples, connections, failed FROM public.kamille_worker_erase_health()",
        )
        .fetch_optional(db)
        .await
        .map_err(|_| ())?
        {
            samples += i64::from(rows);
            connections += i64::from(erased);
            failed |= error;
            continue;
        } else {
            true
        };
        return if failed {
            Err(())
        } else {
            Ok(json!({"samples":samples,"connections":connections,"done":done}))
        };
    }
}

async fn weather(db: &PgPool) -> Result<Value, ()> {
    let now = chrono::Utc::now().naive_utc();
    let places = sqlx::query_as::<_, (i32, i32, chrono::NaiveDate, bool)>(
        "SELECT lat,lon,yesterday,due FROM public.kamille_worker_weather_plan()",
    )
    .fetch_all(db)
    .await
    .map_err(|_| ())?;
    let mut fetched = 0;
    let mut failed = 0;
    for &(lat, lon, day, due) in &places {
        if !due {
            continue;
        }
        let forecast =
            crate::weather_provider::fetch(lat, lon, day, day + chrono::Days::new(7), false, now)
                .await;
        if let Some(data) = forecast
            && sqlx::query("SELECT public.kamille_worker_weather_store($1)")
                .bind(data)
                .execute(db)
                .await
                .is_ok()
        {
            fetched += 1;
        } else {
            failed += 1;
        }
    }
    if failed > 0 {
        tracing::warn!(failed, "weather refresh failed");
    }
    Ok(json!({"places":places.len(),"fetched":fetched,"failed":failed}))
}

async fn notifications(db: &PgPool) -> Result<Value, ()> {
    let deleted = prune(db, "notifications", i64::MAX, 1)
        .await
        .map_err(|_| ())?;
    let mut result = json!({"deleted":deleted,"mealPhotos":{}});
    for (rule, key) in [
        ("meal-upload", "expiredUploads"),
        ("meal-orphan", "orphanPhotos"),
        ("meal-leftover", "leftoverFiles"),
        ("meal-account", "deletedAccountFiles"),
        ("forgotten-uploads", "forgottenUploads"),
    ] {
        match prune(db, rule, i64::MAX, 1).await {
            Ok(n) => result["mealPhotos"][key] = json!(n),
            Err(_) => {
                tracing::warn!(rule, "meal photo cleanup failed");
                result["mealPhotos"] = Value::Null;
                break;
            }
        }
    }
    for (rule, key) in [
        ("abandoned", "abandonedUploads"),
        ("comment-emails", "commentEmails"),
        ("problems", "problems"),
        ("route-timings", "routeTimings"),
        ("push-devices", "pushDevices"),
        ("counters", "counters"),
    ] {
        let count = prune(db, rule, i64::MAX, 1)
            .await
            .map_err(|_| tracing::warn!(rule, "optional cleanup failed"))
            .ok();
        result[key] = json!(count);
    }
    Ok(result)
}

async fn execute(
    plans: &impl check_ins::Plans,
    q: &bullmq::Queue,
    store: &impl storage::Store,
    name: &str,
    db: &PgPool,
    conn: &RedisConnectionOptions,
) -> Result<Value, ()> {
    match name {
        "github-poll" => github::poll(db, conn).await,
        "check-in-notify" => check_ins::run(db, q, plans).await,
        "storage-erasure" => storage::run(db, store).await,
        "notification-prune" => notifications(db).await,
        "weather-finalize" => weather(db).await,
        "apple-health-erasure" => erase_health(db).await,
        "idempotency-key-prune" => {
            let deleted = prune(db, "idempotency", 5000, usize::MAX)
                .await
                .map_err(|_| ())?;
            let log = prune(db, "task-sync", 5000, usize::MAX)
                .await
                .map_err(|_| ())?;
            Ok(json!({"deleted":deleted,"taskSyncLog":log}))
        }
        "sync-run-prune" => {
            let deleted = prune(db, "sync-runs", 1000, usize::MAX)
                .await
                .map_err(|_| ())?;
            let clients = prune(db, "oauth-clients", 500, usize::MAX)
                .await
                .map_err(|_| tracing::warn!("OAuth client cleanup failed"))
                .ok();
            Ok(json!({"deleted":deleted,"oauthClients":clients}))
        }
        "spotify-cleanup" => {
            prune(db, "spotify", i64::MAX, 1).await.map_err(|_| ())?;
            Ok(Value::Null)
        }
        "expired-row-prune" => {
            let mut result = json!({});
            let mut failed = false;
            for rule in EXPIRED {
                match prune(db, rule, 5000, 20).await {
                    Ok(count) => result[rule] = json!(count),
                    Err(_) => {
                        tracing::warn!(rule, "expired row cleanup failed");
                        failed = true;
                    }
                }
            }
            result["jobHistory"] = history(conn).await?;
            if failed { Err(()) } else { Ok(result) }
        }
        _ => Err(()),
    }
}

async fn report_failure(db: &PgPool, job: &Job, error: &bullmq::Error) {
    if !matches!(error, bullmq::Error::Unrecoverable(_))
        && job.attempts_made().saturating_add(1) < job.opts().attempts.unwrap_or(1)
    {
        return;
    }
    record_problem(db, job.name()).await;
}

async fn poll_problem(db: &PgPool, provider: &str, problems: Vec<uuid::Uuid>) -> Result<(), ()> {
    if !problems.is_empty() {
        let enabled = match std::env::var("PROBLEM_ALERTS_EMAIL")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "on" => true,
            "off" => false,
            _ => std::env::var("NODE_ENV").as_deref() == Ok("production"),
        };
        if sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_poll_problem($1,$2,$3)")
            .bind(provider)
            .bind(problems)
            .bind(enabled)
            .fetch_one(db)
            .await
            .map_err(|_| ())?
            && crate::identity::worker_alert(db, &format!("{provider}-poll"))
                .await
                .is_err()
        {
            tracing::warn!("could not confirm provider poll alert delivery");
        }
    }
    Ok(())
}
async fn record_problem(db: &PgPool, name: &str) {
    let safe = if schedules::native(name)
        || matches!(
            name,
            "media-catalog-warm"
                | "hardcover-catalog"
                | "hardcover-covers"
                | "food-pictures"
                | "push-alert"
                | "push-badge"
                | "check-in-alert"
                | "github-sync"
                | "todoist-push"
                | "hardcover-push"
                | "hevy-export"
                | "goodreads-match"
                | "goodreads-import"
                | "letterboxd-match"
                | "letterboxd-import"
        ) {
        name
    } else {
        "unknown"
    };
    if !matches!(
        tokio::time::timeout(
            Duration::from_secs(2),
            sqlx::query("SELECT public.kamille_worker_failed($1)")
                .bind(safe)
                .execute(db)
        )
        .await,
        Ok(Ok(_))
    ) {
        tracing::warn!(job = safe, "could not record terminal failure");
        return;
    }
    if !matches!(
        tokio::time::timeout(
            Duration::from_secs(10),
            crate::identity::worker_alert(db, safe)
        )
        .await,
        Ok(Ok(()))
    ) {
        tracing::warn!(job = safe, "could not confirm worker alert delivery");
    }
}

pub struct Runtime {
    workers: Vec<(Arc<Worker>, JoinHandle<()>)>,
    pumps: Vec<effects::Pump>,
    db: PgPool,
}
pub async fn start(
    plans: Option<impl check_ins::Plans>,
    store: impl storage::Store,
) -> Result<Option<Runtime>, &'static str> {
    // Validate before launching any worker or changing recurring schedules.
    picture_worker(schedules::standalone(), env::var("KAMILLE_RUST_PICTURES"))?;
    match env::var("KAMILLE_STANDALONE").as_deref() {
        Err(env::VarError::NotPresent) | Ok("0") => {}
        Ok("1")
            if [
                "KAMILLE_RUST_JOBS",
                "KAMILLE_RUST_BOOK_IMPORTS",
                "KAMILLE_RUST_LETTERBOXD",
                "KAMILLE_RUST_TODOIST",
                "KAMILLE_RUST_HARDCOVER",
                "KAMILLE_RUST_HEVY_EXPORT",
                "KAMILLE_RUST_GITHUB_SYNC",
            ]
            .iter()
            .all(|k| env::var(k).as_deref() == Ok("1"))
                && matches!(env::var("KAMILLE_RUST_PUSH").as_deref(), Ok("0" | "1"))
                && (env::var("KAMILLE_RUST_PUSH").as_deref() != Ok("0") || !push::configured()) => {
        }
        _ => return Err("incomplete standalone worker configuration"),
    }
    match env::var("KAMILLE_RUST_JOBS").as_deref() {
        Err(env::VarError::NotPresent) | Ok("0") => return Ok(None),
        Ok("1") if plans.is_some() => {}
        _ => return Err("invalid worker configuration"),
    }
    if crate::integration_key::Key::load().is_none() {
        return Err("missing integration encryption key");
    }
    let email = env::var("EMAIL_DELIVERY").unwrap_or_default();
    if !matches!(
        email.trim().to_ascii_lowercase().as_str(),
        "live" | "allowlist" | "off"
    ) {
        return Err("set explicit worker EMAIL_DELIVERY mode");
    }
    if email.trim().eq_ignore_ascii_case("live")
        && ["CLOUDFLARE_ACCOUNT_ID", "CLOUDFLARE_EMAIL_API_TOKEN"]
            .iter()
            .any(|k| env::var(k).map_or(true, |v| v.trim().is_empty()))
    {
        return Err("missing worker mail configuration");
    }
    let url = env::var("REDIS_URL").map_err(|_| "missing Redis URL")?;
    if !url.starts_with("redis://") && !url.starts_with("rediss://") {
        return Err("invalid Redis URL");
    }
    let media = ["TMDB", "HARDCOVER", "COVERS"]
        .iter()
        .any(|k| daily_limit(k) > 0);
    let database =
        env::var("KAMILLE_JOBS_DATABASE_URL").map_err(|_| "missing jobs database URL")?;
    tokio::time::timeout(
        Duration::from_secs(30),
        launch(
            &database,
            &url,
            media,
            store,
            plans.ok_or("jobs require writer")?,
        ),
    )
    .await
    .map_err(|_| "jobs startup timeout")?
    .map(Some)
}

async fn connect_database(database: &str, push: bool) -> Result<PgPool, &'static str> {
    let opts = PgConnectOptions::from_str(database)
        .map_err(|_| "invalid jobs database URL")?
        .application_name(if push {
            "kamille-push"
        } else {
            "kamille-maintenance"
        })
        .options([("statement_timeout", "15000"), ("timezone", "UTC")])
        .disable_statement_logging();
    let db = PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(3))
        .connect_with(opts)
        .await
        .map_err(|_| "jobs database unavailable")?;
    let safe: bool = sqlx::query_scalar(concat!(
        "SELECT NOT rolsuper AND NOT rolcreaterole AND NOT rolcreatedb
                AND NOT rolbypassrls AND NOT rolreplication
                AND NOT EXISTS (SELECT FROM pg_catalog.pg_auth_members WHERE member = r.oid)
                AND NOT has_schema_privilege('public', 'CREATE')
                AND has_function_privilege('public.kamille_worker_claim_alert(text)', 'EXECUTE')
                AND has_function_privilege('public.kamille_worker_failed(text)', 'EXECUTE')
                AND has_function_privilege('public.kamille_worker_badges()', 'EXECUTE') = $1
                AND has_function_privilege('public.kamille_worker_ack_badge(text,uuid)', 'EXECUTE') = $1
                AND has_function_privilege('public.kamille_worker_calendar_problem(uuid[],boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_poll_problem(text,uuid[],boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_github_claim_link()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_github_link(uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_github_start(text)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_github_step(uuid,uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_film_next(text,uuid)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_film_match(text,uuid,uuid,timestamp,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_film_apply(text,uuid,integer)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_film_finish(text,uuid,integer,text,boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_hardcover_access(text,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_books_next(text,uuid,boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_books_match(text,uuid,integer,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_books_apply(text,uuid,integer,jsonb,boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_whoop_targets()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_whoop(uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_whoop_link(uuid,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_whoop_claim_link()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_whoop_request()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_summary_request(uuid,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_summary_candidates(uuid)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_summary_state(text,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_summary_window(text,date,date,text,date,uuid)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_hevy_request()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_hevy_targets()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_hevy_sync(uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_hevy_claim_link()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_hevy_link(uuid,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_strava_targets()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_strava(uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_strava_request()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_strava_refresh(jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_strava_claim_link()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_strava_link(uuid,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_strava_may_revoke(text)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_strava_reports()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_strava_report(uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_spotify_claim_link()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_spotify_link(uuid,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_spotify_targets()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_spotify(uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_spotify_request()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_library_ticket()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_library_connect(uuid,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_shelf_targets()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_shelf(text,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_shelf_request()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_todoist(text,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_todoist_request()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_todoist_targets()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_import_dispatch(boolean,boolean,uuid)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_book_lookup(integer,text)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_screen_hits(jsonb,timestamp)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_screen_detail(text,integer,jsonb,timestamp)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_person(uuid,integer,timestamp,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_hevy_due(text)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_hevy_export(text,uuid,uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_github_targets()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_github_disconnect(uuid,boolean,uuid)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_calendar_request()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_calendar_answer(uuid,boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_calendar_claim_link()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_calendar_link(uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_calendar_targets()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_calendar_start(uuid)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_calendar_step(uuid,uuid,text,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_food_entries()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_food_keys(jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_picture_gate(text,text,integer)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_picture_lookup()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_picture_match(text,text,timestamp,jsonb,integer,boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_picture_due(uuid)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_picture_retry(uuid,timestamp,text,integer)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_picture_reserve(uuid,timestamp,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_picture_save(uuid,timestamp,uuid,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_covers(text,uuid,uuid[],boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_cover_reserve(text,uuid,text,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_cover_save(text,uuid,text,uuid,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_book_cache(jsonb,boolean,timestamp)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_check_alert(text,uuid,date,text)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_check_ins()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_announce(text,uuid,date)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_catalog_screen(jsonb,jsonb,text)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_expired_imports(boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_screen_sweep()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_seasons(uuid,timestamp)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_season(uuid,integer,timestamp,jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_tmdb_images(text,jsonb,jsonb,timestamp)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_catalog_books(jsonb,jsonb,boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_catalog_claim(text,integer)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_catalog_finish(text,integer,integer,integer)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_social_cleanup()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_social_alert(boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_dispatch()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_dispatched(text,text,uuid,uuid)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_storage_claim(text)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_storage_finish(uuid,timestamp,boolean)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_storage_remaining()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_move_claim(text)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_move_finish(uuid,timestamp,text,text,bigint,bigint,bigint)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_expire_operations()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_push(uuid,uuid,bigint)', 'EXECUTE') = $1
                AND has_function_privilege('public.kamille_worker_push_result(text,text,uuid,text,timestamptz)', 'EXECUTE') = $1
                AND has_function_privilege('public.kamille_worker_prune(text)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_weather_plan()', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_weather_store(jsonb)', 'EXECUTE') <> $1
                AND has_function_privilege('public.kamille_worker_erase_health()', 'EXECUTE') <> $1
                AND NOT EXISTS (
                    SELECT FROM pg_catalog.pg_class c
                    JOIN pg_catalog.pg_namespace n ON c.relnamespace = n.oid
                    WHERE n.nspname = 'public' AND c.relkind IN ('r','p','v','m')
                    AND (", include_str!("../restricted_tables.sql"), ")
                )
         FROM pg_catalog.pg_roles r WHERE rolname = current_user"),
    )
    .bind(push)
    .fetch_one(&db)
    .await
    .map_err(|_| "jobs privilege check failed")?;
    if !safe {
        return Err("unexpected worker privileges");
    }
    Ok(db)
}

fn daily_limit(key: &str) -> i32 {
    env::var(format!("MEDIA_CATALOG_{key}_DAILY"))
        .ok()
        .and_then(|v| {
            let v = v.trim();
            if !v.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            v.parse().ok().filter(|n| (1..=720).contains(n))
        })
        .unwrap_or(0)
}

pub async fn launch(
    database: &str,
    url: &str,
    media: bool,
    store: impl storage::Store,
    plans: impl check_ins::Plans,
) -> Result<Runtime, &'static str> {
    if store.bucket().is_none_or(|s| s.is_empty()) {
        return Err("missing worker storage configuration");
    }
    let store = Arc::new(store);
    let db = connect_database(database, false).await?;
    let conn = RedisConnectionOptions::new().url(url);
    schedules::install(&conn, media)
        .await
        .map_err(|_| "could not verify BullMQ schedules")?;
    let dispatch = schedules::connect("kamille", &conn)
        .await
        .map_err(|_| "provider queue unavailable")?;
    let dispatch = Arc::new(dispatch);
    let queue = Arc::new(
        schedules::connect(schedules::primary(), &conn)
            .await
            .map_err(|_| "check-in queue unavailable")?,
    );
    let push = Arc::new(
        schedules::connect("kamille-push", &conn)
            .await
            .map_err(|_| "push queue unavailable")?,
    );
    let send_push = env::var("KAMILLE_RUST_PUSH").as_deref() == Ok("1") || push::configured();
    let plans = Arc::new(plans);
    let cover_store = store.clone();
    let social_push = push.clone();
    let provider_jobs = queue.clone();
    let pool = db.clone();
    let worker = Worker::with_options(
        schedules::primary(),
        move |mut job: Job, _| {
            let db = pool.clone();
            let store = store.clone();
            let queue = queue.clone();
            let push = push.clone();
            let plans = plans.clone();
            let conn = conn.clone();
            async move {
                if hardcover::imports::enabled()
                    && matches!(job.name(), "goodreads-match" | "goodreads-import")
                {
                    let result = hardcover::imports::run(&db, &queue, &push, send_push, &job).await;
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    return result;
                }
                if tmdb::letterboxd::enabled()
                    && matches!(job.name(), "letterboxd-match" | "letterboxd-import")
                {
                    let result = tmdb::letterboxd::run(&db, &queue, &push, send_push, &job).await;
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    return result;
                }
                if hardcover::library::enabled() && job.name() == "hardcover-push" {
                    let result = hardcover::library::push(&db, &queue, job.data()).await;
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    return result;
                }
                if todoist::enabled() && job.name() == "todoist-push" {
                    let result = todoist::run(&db, &queue, &job).await;
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    return result;
                }
                if hevy::enabled() && job.name() == "hevy-export" {
                    let result = hevy::run(&db, &queue, job.data()).await;
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    return result;
                }
                if github::enabled() && job.name() == "github-sync" {
                    let result = github::run(&db, &queue, job.data()).await;
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    return result;
                }
                if job.name() == "hardcover-catalog" {
                    let result = book_cache::run(&db, job.data()).await;
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    return result;
                }
                if job.name() == "hardcover-covers" {
                    let result = covers::run(&db, &queue, store.as_ref(), job.data()).await;
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    return result;
                }
                if job.name() == "check-in-alert" {
                    let result = check_ins::alert(&db, &push, &mut job, send_push).await;
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    return result;
                }
                let name = job.name();
                if !schedules::native(name) || job.data() != &json!({}) {
                    let error = bullmq::Error::Unrecoverable("unexpected maintenance job".into());
                    report_failure(&db, &job, &error).await;
                    return Err(error);
                }
                let attempt = job.attempts_made() + 1;
                let result = if name == "summary-emails" {
                    summaries::poll(&db).await
                } else if name == "hevy-poll" {
                    hevy::import::poll(&db).await
                } else if name == "hardcover-poll" {
                    hardcover::library::poll(&db, &queue).await
                } else if name == "todoist-poll" {
                    todoist::poll(&db).await
                } else if name == "spotify-poll" {
                    spotify::poll(&db).await
                } else if name == "strava-poll" {
                    strava::poll(&db, store.as_ref()).await
                } else if name == "whoop-poll" {
                    whoop::poll(&db).await
                } else if name == "google-calendar-poll" {
                    calendar::poll(&db).await
                } else if name == "tmdb-catalog-refresh" {
                    tmdb::daily::run(&db, &push, send_push).await
                } else {
                    execute(plans.as_ref(), &queue, store.as_ref(), name, &db, &conn).await
                };
                tracing::info!(name, attempt, ok = result.is_ok(), "maintenance job");
                let result = result.map_err(|_| {
                    bullmq::Error::ProcessingError("maintenance could not finish".into())
                });
                if let Err(error) = &result {
                    report_failure(&db, &job, error).await;
                }
                result
            }
        },
        WorkerOptions::new()
            .concurrency(1)
            .connection(RedisConnectionOptions::new().url(url)),
    )
    .await
    .map_err(|_| "could not start maintenance worker")?;
    let pump = effects::Pump::cleanup(db.clone());
    let social = effects::Pump::social(db.clone(), social_push, send_push);
    let links = effects::Pump::links(db.clone());
    let submissions = effects::Pump::dispatch(db.clone(), dispatch, provider_jobs.clone());
    let mut runtime = Runtime::consume(
        worker,
        db.clone(),
        "maintenance",
        vec![
            pump,
            submissions,
            links,
            social,
            effects::Pump::watchlist(db.clone()),
            effects::Pump::imports(db.clone(), provider_jobs.clone()),
            effects::Pump::strava(db.clone(), cover_store.clone()),
            effects::Pump::library_connection(db.clone()),
            effects::Pump::shelf(db.clone(), provider_jobs.clone()),
            effects::Pump::spotify_account(db.clone()),
            effects::Pump::todoist(db.clone()),
            effects::Pump::spotify(db.clone()),
            effects::Pump::strava_account(db.clone()),
            effects::Pump::refresh_strava(db.clone(), cover_store.clone()),
            effects::Pump::hevy(db.clone()),
            effects::Pump::hevy_account(db.clone()),
            effects::Pump::whoop(db.clone(), true),
            effects::Pump::whoop(db.clone(), false),
            effects::Pump::mail(db.clone()),
            effects::Pump::calendar(db.clone()),
            effects::Pump::calendar_grants(db.clone()),
            effects::Pump::github_grants(db.clone()),
        ],
    );
    if github::enabled() {
        runtime
            .pumps
            .push(effects::Pump::github(db.clone(), provider_jobs));
    }
    if media {
        let catalog = Worker::with_options(
            "kamille-media",
            move |job: Job, _| {
                let store = cover_store.clone();
                let pool = db.clone();
                async move {
                    let result = if job.name() == "media-catalog-warm" && job.data() == &json!({}) {
                        warm(&pool, store.as_ref()).await.map_err(|_| {
                            bullmq::Error::ProcessingError("catalogue worker unavailable".into())
                        })
                    } else {
                        Err(bullmq::Error::Unrecoverable(
                            "unexpected catalogue job".into(),
                        ))
                    };
                    if let Err(err) = &result {
                        report_failure(&pool, &job, err).await;
                    }
                    result
                }
            },
            WorkerOptions::new()
                .concurrency(1)
                .connection(RedisConnectionOptions::new().url(url)),
        )
        .await;
        match catalog {
            Ok(worker) => runtime.workers.push(Runtime::listen(worker, "catalogue")),
            Err(_) => {
                runtime.stop().await;
                return Err("could not start catalogue worker");
            }
        }
    }
    Ok(runtime)
}

async fn warm(db: &PgPool, store: &impl storage::Store) -> Result<Value, ()> {
    let (books, screen, cover) = tokio::join!(
        async {
            match (daily_limit("HARDCOVER"), settings::hardcover_catalog()) {
                (limit @ 1.., Some(key)) => hardcover::run(db, limit, &key).await,
                _ => Ok(json!("disabled")),
            }
        },
        async {
            match (daily_limit("TMDB"), settings::tmdb()) {
                (limit @ 1.., Some(access)) => tmdb::run(db, limit, &access).await,
                _ => Ok(json!("disabled")),
            }
        },
        covers::catalog(db, store, daily_limit("COVERS"))
    );
    Ok(json!({"hardcover":books?,"tmdb":screen?,"covers":cover?}))
}
impl Runtime {
    pub fn health(&self) -> Vec<Box<dyn Fn() -> bool + Send + Sync>> {
        self.workers
            .iter()
            .map(|(worker, events)| {
                let worker = Arc::downgrade(worker);
                let events = events.abort_handle();
                Box::new(move || {
                    !events.is_finished()
                        && worker
                            .upgrade()
                            .is_some_and(|w| w.is_running() && !w.is_paused())
                }) as Box<dyn Fn() -> bool + Send + Sync>
            })
            .chain(self.pumps.iter().map(effects::Pump::health))
            .collect()
    }
    fn consume(worker: Worker, db: PgPool, queue: &'static str, pumps: Vec<effects::Pump>) -> Self {
        Self {
            workers: vec![Self::listen(worker, queue)],
            db,
            pumps,
        }
    }
    fn listen(worker: Worker, queue: &'static str) -> (Arc<Worker>, JoinHandle<()>) {
        let worker = Arc::new(worker);
        let source = worker.clone();
        // Drain the crate's unbounded receiver even for successfully completed jobs.
        let events = tokio::spawn(async move {
            while let Some(event) = source.next_event().await {
                match event {
                    WorkerEvent::Error(_) => tracing::error!(queue, "worker connection error"),
                    WorkerEvent::Failed { .. } => tracing::warn!(queue, "job failed"),
                    WorkerEvent::Stalled { .. } => tracing::warn!(queue, "job stalled"),
                    WorkerEvent::Completed { .. } => tracing::info!(queue, "job completed"),
                    WorkerEvent::Closed => break,
                    _ => {}
                }
            }
        });
        (worker, events)
    }
    pub async fn stop(self) {
        let mut drains = tokio::task::JoinSet::new();
        for pump in self.pumps {
            drains.spawn(pump.stop());
        }
        for (worker, events) in self.workers {
            drains.spawn(async move {
                if !matches!(
                    tokio::time::timeout(Duration::from_secs(26), worker.close(25000)).await,
                    Ok(Ok(()))
                ) {
                    tracing::error!("worker shutdown timed out");
                }
                events.abort();
                let _ = events.await;
            });
        }
        while drains.join_next().await.is_some() {}
        let _ = tokio::time::timeout(Duration::from_secs(2), self.db.close()).await;
    }
}

fn picture_worker(
    standalone: bool,
    flag: Result<String, env::VarError>,
) -> Result<bool, &'static str> {
    match flag.as_deref() {
        Ok("1") => Ok(true),
        Ok("0") => Ok(false),
        Err(env::VarError::NotPresent) if !standalone => Ok(false),
        _ => Err("set KAMILLE_RUST_PICTURES to 0 or 1"),
    }
}

#[test]
fn standalone_pictures_require_an_explicit_switch() {
    assert!(picture_worker(true, Ok("1".into())).unwrap());
    assert!(!picture_worker(true, Ok("0".into())).unwrap());
    assert!(picture_worker(true, Err(env::VarError::NotPresent)).is_err());
    assert!(!picture_worker(false, Err(env::VarError::NotPresent)).unwrap());
    for raw in ["", "true", "off", " 0", "2"] {
        assert!(picture_worker(true, Ok(raw.into())).is_err());
    }
}

// Pictures already have a dedicated queue, so no pending jobs or schedules
// have to move. Keep them off the maintenance worker during slow image reads.
pub async fn start_pictures<F, Fut>(enabled: bool, run: F) -> Result<Option<Runtime>, &'static str>
where
    F: Fn(PgPool) -> Fut + Send + Sync + 'static + Copy,
    Fut: Future<Output = Result<Value, sqlx::Error>> + Send + 'static,
{
    if !picture_worker(schedules::standalone(), env::var("KAMILLE_RUST_PICTURES"))? {
        return Ok(None);
    }
    if !enabled {
        return Err("picture jobs require maintenance");
    }
    let database = env::var("KAMILLE_JOBS_DATABASE_URL").map_err(|_| "no jobs database")?;
    let url = env::var("REDIS_URL").map_err(|_| "no jobs redis")?;
    let db = connect_database(&database, false).await?;
    let conn = RedisConnectionOptions::new().url(&url);
    tokio::time::timeout(Duration::from_secs(12), async move {
        let q = schedules::connect("kamille-pictures", &conn).await?;
        q.set_global_concurrency(1).await?;
        q.close().await;
        let pool = db.clone();
        let worker = Worker::with_options(
            "kamille-pictures",
            move |job: Job, _| {
                let db = pool.clone();
                async move {
                    let result = if job.name() != "food-pictures" || job.data() != &json!({}) {
                        Err(bullmq::Error::Unrecoverable(
                            "unexpected picture job".into(),
                        ))
                    } else {
                        run(db.clone()).await.map_err(|_| {
                            bullmq::Error::ProcessingError("picture processing unavailable".into())
                        })
                    };
                    if let Err(error) = &result {
                        report_failure(&db, &job, error).await;
                    }
                    result
                }
            },
            WorkerOptions::new().concurrency(1).connection(conn),
        )
        .await?;
        Ok::<_, bullmq::Error>(Some(Runtime::consume(worker, db, "pictures", vec![])))
    })
    .await
    .map_err(|_| "picture worker startup timeout")?
    .map_err(|_| "picture worker unavailable")
}
