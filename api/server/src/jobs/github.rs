//! Run incremental and historical syncs through the same per-account job.
//! A scheduled tick must never replace a pending, rate-limited continuation.
mod connection;
mod pages;
mod sync;
use crate::integration_key::Key;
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

/// What one round has found.
pub(super) struct Round {
    /// Who gets a sync now. Without the settings of GitHub there is no such list.
    pub due: Option<Vec<String>>,
    /// How many have one that runs.
    pub busy: usize,
    pub cleaned: i32,
    pub failed: usize,
}

pub(super) async fn round(db: &PgPool) -> Result<Round, ()> {
    let app = App::configured()?;
    let targets: Vec<(Uuid, String, String)> =
        sqlx::query_as("SELECT * FROM public.kamille_worker_github_targets()")
            .fetch_all(db)
            .await
            .map_err(|_| ())?;
    let (left, targets): (Vec<_>, Vec<_>) = targets
        .into_iter()
        .partition(|(_, _, phase)| phase == "cleanup");
    let mut round = Round {
        due: None,
        busy: 0,
        cleaned: 0,
        failed: 0,
    };
    // Somebody who has disconnected must not wait for the settings. Without the ID, the secret or
    // the slug of the app, GitHub is not asked, and the keys and the counts go anyway.
    for (account, _, _) in left {
        match App::cleanup(app.as_ref(), db, account, None).await {
            Ok(changed) => round.cleaned += i32::from(changed),
            Err(()) => round.failed += 1,
        }
    }
    if app.is_some() {
        let mut due = vec![];
        for (_, user, phase) in targets {
            match phase.as_str() {
                "busy" => round.busy += 1,
                "sync" => due.push(user),
                _ => round.failed += 1,
            }
        }
        round.due = Some(due);
    }
    Ok(round)
}

pub(super) fn enabled() -> bool {
    std::env::var("KAMILLE_RUST_GITHUB_SYNC").as_deref() == Ok("1")
}

/// How a sync ended that did not fail.
pub(super) enum Synced {
    NotConfigured,
    /// Nobody asked for one, or this person's account cannot have one now.
    Nobody,
    /// What it did, and the next one if there is more to read.
    Done(Value, Option<Next>),
}

/// The sync that goes on where one has stopped.
#[derive(Debug)]
pub(super) struct Next {
    pub user: String,
    pub later: Duration,
}

/// One sync, for this person or for the next one who asked for it.
pub(super) async fn sync(db: &PgPool, user: Option<&str>) -> Result<Synced, ()> {
    let Some(app) = App::configured()? else {
        return Ok(Synced::NotConfigured);
    };
    let done = sync::once(db, user, &app, sync::RUN).await;
    Ok(done
        .map_err(|_| ())?
        .map_or(Synced::Nobody, |(stats, next)| Synced::Done(stats, next)))
}

#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod tokens;
