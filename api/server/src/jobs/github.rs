//! Run incremental and historical syncs through the same per-account job.
//! A scheduled tick must never replace a pending, rate-limited continuation.
mod connection;
mod pages;
mod sync;
use super::schedules;
use crate::integration_key::Key;
use bullmq::{
    options::{DeduplicationOptions, RedisConnectionOptions},
    types::{BackoffStrategy, RemoveOnFinish},
};
pub(super) use connection::drain;
use kamille_platform::{connections::valid_slug, outside, settings};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

struct App {
    id: String,
    secret: String,
    key: Key,
    client: reqwest::Client,
    api: url::Url,
    token: url::Url,
}

impl App {
    fn configured() -> Result<Option<Self>, ()> {
        let slug = settings::read("GITHUB_APP_SLUG").map(|slug| slug.to_ascii_lowercase());
        let (Some((id, secret)), Some(_)) = (
            settings::credentials("github"),
            slug.filter(|slug| valid_slug(slug)),
        ) else {
            return Ok(None);
        };
        Ok(Some(App {
            api: url::Url::parse(outside::service("https://api.github.com/")).map_err(|_| ())?,
            token: url::Url::parse(outside::service(
                "https://github.com/login/oauth/access_token",
            ))
            .map_err(|_| ())?,
            id,
            secret,
            key: Key::load().ok_or(())?,
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(4))
                .user_agent("Kamille")
                .build()
                .map_err(|_| ())?,
        }))
    }

    async fn cleanup(
        app: Option<&Self>,
        db: &PgPool,
        account: Uuid,
        ticket: Option<Uuid>,
    ) -> Result<bool, ()> {
        let mut tx = db.begin().await.map_err(|_| ())?;
        const SQL: &str = "SELECT public.kamille_worker_github_disconnect($1,$2,$3)";
        let packet: Option<Value> = sqlx::query_scalar(SQL)
            .bind(account)
            .bind(false)
            .bind(ticket)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ())?;
        let Some(packet) = packet else {
            return Ok(false);
        };
        // As in interactive disconnect, provider revocation is best effort.
        // Local cleanup must still run if a token has expired or was corrupted.
        if let (Some(cipher), Some(iv)) = (packet["access"].as_str(), packet["iv"].as_str()) {
            let mut revoked = false;
            if let Some(app) = app
                && let Some(token) = app.key.open(cipher, iv)
            {
                let mut url = app.api.join("applications").map_err(|_| ())?;
                url.path_segments_mut()
                    .map_err(|_| ())?
                    .push(&app.id)
                    .push("grant");
                revoked = app
                    .client
                    .delete(url)
                    .basic_auth(&app.id, Some(&app.secret))
                    .header("Accept", "application/vnd.github+json")
                    .header("X-GitHub-Api-Version", "2022-11-28")
                    .json(&json!({"access_token":token}))
                    .send()
                    .await
                    .is_ok_and(|r| r.status().is_success() || r.status() == 404);
            }
            if !revoked {
                tracing::warn!("GitHub grant revocation could not be confirmed");
            }
        }
        let done: Option<Value> = sqlx::query_scalar(SQL)
            .bind(account)
            .bind(true)
            .bind(ticket)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ())?;
        if done != Some(Value::Bool(true)) {
            return Err(());
        }
        tx.commit().await.map_err(|_| ())?;
        Ok(true)
    }
}

pub(super) async fn poll(db: &PgPool, conn: &RedisConnectionOptions) -> Result<Value, ()> {
    let app = App::configured()?;
    let targets: Vec<(Uuid, String, String)> =
        sqlx::query_as("SELECT * FROM public.kamille_worker_github_targets()")
            .fetch_all(db)
            .await
            .map_err(|_| ())?;
    let (left, targets): (Vec<_>, Vec<_>) = targets
        .into_iter()
        .partition(|(_, _, phase)| phase == "cleanup");
    let (mut queued, mut busy, mut cleaned, mut failures) = (0, 0, 0, 0);
    // Somebody who has disconnected must not wait for the settings. Without the ID, the secret or
    // the slug of the app, GitHub is not asked, and the keys and the counts go anyway.
    for (account, _, _) in left {
        match App::cleanup(app.as_ref(), db, account, None).await {
            Ok(changed) => cleaned += i32::from(changed),
            Err(()) => failures += 1,
        }
    }
    if app.is_none() {
        let counts = json!({"checked":0,"queued":0,"busy":0,"cleaned":cleaned});
        return if failures > 0 { Err(()) } else { Ok(counts) };
    }
    let q = schedules::connect(
        if enabled() {
            schedules::primary()
        } else {
            "kamille"
        },
        conn,
    )
    .await
    .map_err(|_| ())?;
    for (_, actor, phase) in targets {
        match phase.as_str() {
            "busy" => busy += 1,
            "sync" => {
                let result = submit(&q, &actor, None).await;
                if result.is_ok() {
                    queued += 1;
                } else {
                    failures += 1;
                }
            }
            _ => failures += 1,
        }
    }
    q.close().await;
    if failures > 0 {
        return Err(());
    }
    Ok(json!({"checked":queued+busy,"queued":queued,"busy":busy,"cleaned":cleaned}))
}

pub(super) fn enabled() -> bool {
    std::env::var("KAMILLE_RUST_GITHUB_SYNC").as_deref() == Ok("1")
}
async fn submit(q: &bullmq::Queue, actor: &str, continuation: Option<u64>) -> Result<(), ()> {
    let follow = continuation.map(|_| true);
    q.add("github-sync", json!({"userId":actor}))
        .attempts(1)
        .delay(Duration::from_millis(continuation.unwrap_or_default()))
        .backoff(BackoffStrategy::Exponential(30000))
        .remove_on_complete(RemoveOnFinish::Count(48))
        .remove_on_fail(RemoveOnFinish::Count(200))
        .deduplication(DeduplicationOptions {
            id: format!("github-sync:{actor}"),
            replace: follow,
            keep_last_if_active: follow,
            ..Default::default()
        })
        .await
        .map(|_| ())
        .map_err(|_| ())
}
pub(super) async fn run(db: &PgPool, q: &bullmq::Queue, data: &Value) -> bullmq::Result<Value> {
    let Some(actor) = data["userId"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
    else {
        return Err(bullmq::Error::Unrecoverable("invalid GitHub sync".into()));
    };
    let failed = || bullmq::Error::Unrecoverable("GitHub sync failed".into());
    let Some(app) = App::configured().map_err(|_| failed())? else {
        return Ok(json!({"skipped":"not_configured"}));
    };
    match sync::execute(db, q, Some(actor), &app).await {
        Ok(None) | Err(sync::Error::Replaced) => Ok(json!({"skipped":"unavailable"})),
        Ok(Some(result)) => Ok(result),
        Err(_) => Err(failed()),
    }
}
pub(super) async fn manual(db: &PgPool, q: &bullmq::Queue) -> Result<bool, ()> {
    let Some(app) = App::configured()? else {
        return Ok(false);
    };
    sync::execute(db, q, None, &app)
        .await
        .map(|r| r.is_some())
        .map_err(|_| ())
}
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod tokens;
