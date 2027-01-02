//! New tokens of Hardcover. It ends the whole connection when it gets a refresh token a second
//! time. So nothing may come between its answer and the database, and as long as the database
//! has the old tokens, nobody here may send them again.
use super::{
    account::{ACCESS, bounded, replacement, revoked, state},
    connection, text,
};
use crate::integration_key::Key;
use kamille_platform::{
    catalogue::Error,
    jobs::tokens::{Locked, Saved, Saves, renew},
    outside, settings,
};
use reqwest::Client;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{sync::watch, time::timeout};
use uuid::Uuid;

/// How long the one who has asked for new tokens waits for their save. A person may be waiting
/// for a search, and the new token works already.
const PATIENCE: Duration = Duration::from_secs(if cfg!(feature = "queue-rehearsal") {
    // The stored tests have saves that need a second try. On a slow machine, too, that one
    // comes before the patience ends.
    4
} else {
    3
});
/// More open renewals than this means that the database has been away for long. Then no new one
/// begins.
const MOST: usize = 500;

/// The person, the connection, and the `iv` of the access token that is replaced. Somebody who
/// connects again has another connection, so nothing of the old one is ever used for it.
type Name = (String, Uuid, String);
/// A token that the database may not have yet. It has no `Debug`, so no log can show it.
#[derive(Clone)]
pub(super) struct Fresh {
    pub token: String,
    pub iv: String,
}
#[derive(Clone)]
pub(super) enum State {
    /// Hardcover has the refresh token and has not answered.
    Asking,
    Given(Fresh),
    /// The token is in the database, or nobody can save it any more.
    Over(End),
}
#[derive(Clone, Copy)]
pub(super) enum End {
    Done,
    /// Another process, or a new connection, has other tokens there.
    Newer,
    Lost,
}
pub(super) type Renewal = watch::Receiver<State>;
static OPEN: LazyLock<Mutex<HashMap<Name, Renewal>>> = LazyLock::new(Default::default);

/// Takes a renewal off the list, also after a panic.
struct Listed(Name);
impl Drop for Listed {
    fn drop(&mut self) {
        OPEN.lock().unwrap().remove(&self.0);
    }
}

fn name(user: &str, tokens: &Value) -> Result<Name, Error> {
    let connection = text(&tokens["id"]).ok_or(())?.parse().map_err(|_| ())?;
    Ok((
        user.into(),
        connection,
        text(&tokens["iv"]).ok_or(())?.into(),
    ))
}
/// The renewal of these tokens, if this process has one. Ask while the account is locked: a save
/// that works needs the lock, so the tokens cannot be replaced between the two. One that gives up
/// needs no lock and may be gone by now. Then the tokens are lost anyway.
pub(super) fn open(user: &str, tokens: &Value) -> Result<Option<Renewal>, Error> {
    let name = name(user, tokens)?;
    Ok(OPEN.lock().unwrap().get(&name).cloned())
}
/// Asks Hardcover for new tokens, and saves them. This goes on when the one who asks is gone,
/// for instance because the person has closed the page.
pub(super) fn start(
    db: &PgPool,
    client: &Client,
    user: &str,
    locked: Locked,
    tokens: Value,
) -> Result<Renewal, Error> {
    let key = Key::load().ok_or(())?;
    let (cipher, nonce) = (text(&tokens["refresh"]), text(&tokens["nonce"]));
    let refresh = key.open(cipher.ok_or(())?, nonce.ok_or(())?).ok_or(())?;
    let (app, secret) = settings::credentials("hardcover").ok_or(())?;
    let name = name(user, &tokens)?;
    let (tell, renewal) = watch::channel(State::Asking);
    let listed = {
        let mut open = OPEN.lock().unwrap();
        let full = open.len() >= MOST;
        match open.entry(name.clone()) {
            Entry::Occupied(other) => return Ok(other.get().clone()),
            Entry::Vacant(_) if full => return Err(Error::Busy),
            Entry::Vacant(free) => free.insert(renewal.clone()),
        };
        Listed(name)
    };
    let request = client
        .post(outside::service("https://api.hardcover.app/oauth2/token"))
        .basic_auth(app, Some(secret))
        .form(&[("grant_type", "refresh_token"), ("refresh_token", &refresh)]);
    let db = db.clone();
    tokio::spawn(async move {
        let (user, connection, _) = listed.0.clone();
        // A new token that nobody has any more.
        let mut unused = None;
        let asked = async {
            let response = request.send().await.ok()?;
            let code = response.status().as_u16();
            let answer = bounded(response, 65536).await.unwrap_or_default();
            Some((code, answer))
        };
        let end = match asked.await {
            Some((code, answer)) => {
                let given = (200..300).contains(&code);
                let new = given.then(|| replacement(&key, &tokens, &answer)).flatten();
                if let Some((token, update)) = new {
                    let iv = update["iv"].as_str().unwrap_or_default().to_owned();
                    let old = update["old"].as_str().unwrap_or_default().to_owned();
                    tell.send_replace(State::Given(Fresh {
                        token: token.clone(),
                        iv: iv.clone(),
                    }));
                    let gone = Arc::new(AtomicBool::new(false));
                    let found = gone.clone();
                    let attempt = move |held| {
                        let (user, update) = (user.clone(), update.clone());
                        let (db, old, iv) = (db.clone(), old.clone(), iv.clone());
                        let saved = renew(db, held, ACCESS, user, update, old, iv);
                        let gone = gone.clone();
                        async move {
                            let saved = saved.await?;
                            // The database says so. A try without an answer may have saved it.
                            gone.store(saved == Saved::Lost, Relaxed);
                            Ok::<_, sqlx::Error>(saved)
                        }
                    };
                    let mut saves = Saves::of(connection);
                    match saves.save("Hardcover", Some(locked), attempt).await {
                        Ok(Saved::Done) => End::Done,
                        Ok(Saved::Newer) => End::Newer,
                        Ok(Saved::Lost) | Err(_) => {
                            unused = found.load(Relaxed).then_some(token);
                            End::Lost
                        }
                    }
                } else {
                    drop(locked);
                    if given || revoked(code, &answer) {
                        // If this fails, the next one who asks is refused as well.
                        let data = json!({"id":tokens["id"],"old":tokens["iv"]});
                        let _ = state(&db, &user, "lost", data).await;
                    }
                    End::Lost
                }
            }
            None => End::Lost,
        };
        // Nobody else gets the token after this.
        tell.send_replace(State::Over(end));
        // The person has disconnected meanwhile, or is gone. What ended the access at Hardcover
        // knew only the old token.
        if let Some(token) = unused
            && connection::revoke(&token).await.is_none()
        {
            tracing::warn!("Hardcover did not confirm the end of a token that nobody uses");
        }
        drop(listed);
    });
    Ok(renewal)
}

/// The new token, or `None` if the database has the right one now. The one who has started the
/// renewal is the `first`, and waits for the save a little.
pub(super) async fn token(mut renewal: Renewal, first: bool) -> Result<Option<Fresh>, Error> {
    // An error means that the program ends.
    let answered = renewal.wait_for(|state| !matches!(state, State::Asking));
    let mut state = answered.await.map_err(|_| ())?.clone();
    let mut fresh = None;
    if let State::Given(given) = state.clone() {
        if first {
            let over = renewal.wait_for(|state| matches!(state, State::Over(_)));
            if let Ok(over) = timeout(PATIENCE, over).await {
                state = over.map_err(|_| ())?.clone();
            }
        }
        fresh = Some(given);
    }
    match state {
        State::Over(End::Lost) => Err(Error::Unavailable),
        State::Over(End::Newer) => Ok(None),
        _ => Ok(fresh),
    }
}
/// Waits until the save is over.
pub(super) async fn over(mut renewal: Renewal) {
    let _ = renewal
        .wait_for(|state| matches!(state, State::Over(_)))
        .await;
}

/// Waits until this process has no open renewal.
#[cfg(all(test, feature = "queue-rehearsal"))]
pub(super) async fn none_open() {
    while !OPEN.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{Instant, sleep};

    fn given() -> State {
        State::Given(Fresh {
            token: "new".into(),
            iv: "iv".into(),
        })
    }
    /// What one gets who waits for a renewal, and after how many seconds. Hardcover answers after
    /// two, and the save is over so many seconds later.
    async fn wait(first: bool, save: u64, end: End) -> (Result<Option<String>, ()>, u64) {
        let (tell, renewal) = watch::channel(State::Asking);
        let begin = Instant::now();
        tokio::spawn(async move {
            sleep(Duration::from_secs(2)).await;
            tell.send_replace(given());
            sleep(Duration::from_secs(save)).await;
            tell.send_replace(State::Over(end));
        });
        let fresh = token(renewal.clone(), first).await;
        let waited = begin.elapsed().as_secs();
        over(renewal).await;
        assert_eq!(begin.elapsed().as_secs(), 2 + save);
        let fresh = fresh.map(|fresh| fresh.map(|fresh| fresh.token));
        (fresh.map_err(|_| ()), waited)
    }

    /// The rehearsal has a longer time. This is the one that counts.
    #[cfg(not(feature = "queue-rehearsal"))]
    #[test]
    fn a_person_waits_three_seconds() {
        assert_eq!(PATIENCE, Duration::from_secs(3));
    }
    #[tokio::test(start_paused = true)]
    async fn nobody_waits_long_for_a_save() {
        let new = || Ok(Some("new".to_owned()));
        let most = 2 + PATIENCE.as_secs();
        assert_eq!(wait(true, 1, End::Done).await, (new(), 3));
        assert_eq!(wait(true, 60, End::Done).await, (new(), most));
        // It is not lost before the last try.
        assert_eq!(wait(true, 60, End::Lost).await, (new(), most));
        assert_eq!(wait(false, 60, End::Done).await, (new(), 2));
        assert_eq!(wait(true, 1, End::Newer).await, (Ok(None), 3));
        assert_eq!(wait(true, 1, End::Lost).await, (Err(()), 3));
    }
    #[tokio::test]
    async fn a_renewal_that_stops_does_not_keep_anybody() {
        let (tell, renewal) = watch::channel(State::Asking);
        drop(tell);
        assert!(token(renewal.clone(), true).await.is_err());
        over(renewal).await;
    }
}
