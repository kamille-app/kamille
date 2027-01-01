//! The background jobs. The server owns their queue and schedule.
mod catalog;
mod playlists;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
mod run;

use crate::{
    core::{
        answers::{Start, Ticket},
        spotify::{Ask, Error, Grant, Result, Spotify, text},
        sync::{Cursor, Progress},
    },
    outbound::{
        spotify::Api,
        tokens::{code, encrypt},
        worker,
    },
};
use chrono::Utc;
use kamille_platform::{
    integration_key::Key,
    jobs::{poll_problem, prune},
    settings,
};
use run::Run;
use serde::de::IgnoredAny;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn now() -> i64 {
    Utc::now().timestamp_millis()
}
fn configured() -> Result<Option<(Api, Key)>> {
    let Some(api) = Api::configured()? else {
        return Ok(None);
    };
    Ok(Some((api, Key::load().ok_or(Error::Unavailable)?)))
}

/// Connects the next person who came back from Spotify.
#[expect(
    clippy::result_unit_err,
    reason = "callers only need to know that it failed"
)]
pub async fn drain_link(db: &PgPool) -> std::result::Result<bool, ()> {
    claim(db).await.map_err(|_| ())
}
async fn claim(db: &PgPool) -> Result<bool> {
    let Some(ticket) = worker::claim_link(db).await? else {
        return Ok(false);
    };
    let answer = if let Some((api, key)) = configured()? {
        match link(&api, &key, &ticket).await {
            Ok(v) => v,
            Err(e) => json!({"denied":e==Error::Denied(403)}),
        }
    } else {
        json!({})
    };
    worker::finish_link(db, ticket.id, answer).await?;
    Ok(true)
}
async fn link(spotify: &impl Spotify, key: &Key, ticket: &Ticket) -> Result<Value> {
    let code = code(key, ticket).ok_or(Error::Unavailable)?;
    let tokens = spotify.grant(Grant::Code(&code)).await?;
    let mut d = encrypt(key, &tokens, None)?;
    let access = text(&tokens["access_token"]).ok_or(Error::Unavailable)?;
    let profile = spotify.get(access, Ask::Me).await?;
    d["profile"] = json!(
        text(&profile["account_id"])
            .or_else(|| text(&profile["id"]))
            .ok_or(Error::Unavailable)?
    );
    d["scope"] = json!(tokens["scope"].as_str().unwrap_or("user-read-recently-played user-top-read playlist-read-private playlist-read-collaborative user-library-read"));
    Ok(d)
}

/// The scheduled sync of every account.
#[expect(
    clippy::result_unit_err,
    reason = "callers only need to know that it failed"
)]
pub async fn poll(db: &PgPool) -> std::result::Result<Value, ()> {
    let Some((api, key)) = configured().map_err(|_| ())? else {
        return Ok(json!({"checked":0,"failed":0}));
    };
    sync_all(db, &api, &key).await.map_err(|_| ())
}
async fn sync_all(db: &PgPool, spotify: &impl Spotify, key: &Key) -> Result<Value> {
    prune(db, "spotify", i64::MAX, 1).await?;
    let targets = worker::targets(db).await?;
    let mut problems = vec![];
    let mut all_started = true;
    let mut checked = 0;
    for &account in &targets {
        let start = match worker::start(db, account).await {
            Ok(Some(start)) => start,
            Ok(None) => continue,
            // Another process may hold it. The other accounts do not wait for that.
            Err(_) => {
                all_started = false;
                continue;
            }
        };
        let id = start.run;
        checked += 1;
        let ended = sync(db, spotify, key, account, start, false).await;
        if ended.is_err() {
            problems.push(id);
        }
        // Spotify counts the requests of all accounts together, so the next one would get the
        // same answer. Every poll takes them in another order. With `Quota` the others go on:
        // none of them asks Spotify anything, and each one shows until when it waits.
        if matches!(ended, Err(Error::Rate(_))) {
            break;
        }
    }
    let failed = problems.len();
    poll_problem(db, "spotify", problems)
        .await
        .map_err(|_| Error::Unavailable)?;
    // There is no run that says so, and so the job itself has to fail.
    if !all_started {
        return Err(Error::Unavailable);
    }
    Ok(json!({"checked":checked,"failed":failed}))
}

/// The next sync that a person asked for.
#[expect(
    clippy::result_unit_err,
    reason = "callers only need to know that it failed"
)]
pub async fn drain(db: &PgPool) -> std::result::Result<bool, ()> {
    if settings::credentials("spotify").is_none() {
        return Ok(false);
    }
    let Some(asked) = worker::requested(db).await.map_err(|_| ())? else {
        return Ok(false);
    };
    if let (Some(account), Some(start)) = (asked.account, asked.grant) {
        let Ok(Some((api, key))) = configured() else {
            // The run is open already, and nothing else would end it soon.
            let _ = give_up(db, account, start).await;
            return Err(());
        };
        // The run has stored how it ended.
        let _ = sync(db, &api, &key, account, start, true).await;
    }
    Ok(true)
}

/// Ends a run that could not do anything.
async fn give_up(db: &PgPool, account: Uuid, start: Start) -> Result<()> {
    let cursor = Cursor::of(start.cursor, now());
    let mut report = Progress::new(cursor).report(Err(Error::Unavailable), false, now());
    report["run"] = json!(start.run);
    report["credential"] = json!(start.credential);
    let ended: Option<IgnoredAny> = worker::call(db, account, "error", report).await?;
    ended.map(|_| ()).ok_or(Error::Unavailable)
}

async fn sync(
    db: &PgPool,
    spotify: &impl Spotify,
    key: &Key,
    account: Uuid,
    start: Start,
    manual: bool,
) -> Result<()> {
    let days = settings::spotify_retention_days();
    let mut run = Run::new(db, spotify, key, account, start, manual);
    let out = match days {
        Ok(days) => {
            run.days = days;
            run.sync().await
        }
        Err(_) => Err(Error::Unavailable),
    };
    run.finish(out).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Answers each path, and remembers who asked for it.
    struct Fake {
        token: Result<Value>,
        me: Result<Value>,
        asked: Mutex<Vec<String>>,
    }
    impl Spotify for Fake {
        async fn grant(&self, grant: Grant<'_>) -> Result<Value> {
            let (Grant::Code(text) | Grant::Refresh(text)) = grant;
            self.asked.lock().unwrap().push(text.into());
            self.token.clone()
        }
        async fn get(&self, access: &str, ask: Ask<'_>) -> Result<Value> {
            self.asked.lock().unwrap().push(format!("{access} {ask:?}"));
            self.me.clone()
        }
    }

    #[tokio::test]
    async fn a_link_knows_the_person_and_what_they_allowed() {
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let id = Uuid::from_u128(1);
        let sealed = json!({"id":id,"user":"me","provider":"spotify","operation":"link","data":{"code":"c"}});
        let (cipher, nonce) = key.seal(&sealed.to_string()).unwrap();
        let ticket = json!({"id":id,"user":"me","operation":"link","cipher":cipher,"nonce":nonce});
        let ticket = serde_json::from_value(ticket).unwrap();
        let tokens = json!({"access_token":"a","refresh_token":"r","expires_in":60,"scope":"some"});
        let mut fake = Fake {
            token: Ok(tokens),
            me: Ok(json!({"id":"name","account_id":"stable"})),
            asked: Mutex::default(),
        };
        let linked = link(&fake, &key, &ticket).await.unwrap();
        assert_eq!(linked["profile"], "stable");
        assert_eq!(linked["scope"], "some");
        assert_eq!(*fake.asked.lock().unwrap(), ["c", "a Me"]);
        fake.me = Ok(json!({"id":"name"}));
        let linked = link(&fake, &key, &ticket).await.unwrap();
        assert_eq!(linked["profile"], "name");
        fake.me = Ok(json!({"id":""}));
        let linked = link(&fake, &key, &ticket).await;
        assert_eq!(linked, Err(Error::Unavailable));
        fake.me = Err(Error::Denied(403));
        let linked = link(&fake, &key, &ticket).await;
        assert_eq!(linked, Err(Error::Denied(403)));
    }
}
