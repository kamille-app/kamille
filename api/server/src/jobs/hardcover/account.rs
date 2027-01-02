//! What a person's account at Hardcover is asked. `renewal.rs` gets new tokens.
use super::{
    renewal::{self, Renewal},
    text,
};
use crate::integration_key::Key;
use kamille_platform::{
    catalogue::Error, database::scalar, jobs::tokens::Locked, outside, settings,
};
use reqwest::{Client, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio::time::Instant;

/// Hardcover allows one request a second for each person.
const PAUSE: Duration = Duration::from_millis(1100);

mod real {
    use tokio::time::Instant;
    pub fn now() -> Instant {
        Instant::now()
    }
    pub async fn until(at: Instant) {
        tokio::time::sleep_until(at).await;
    }
}
#[cfg(not(all(test, feature = "queue-rehearsal")))]
use real as clock;
/// A test can let the pauses end at once. This clock is then ahead by all of them, so who
/// reads it still sees each pause in full, and one that is left out is missing. Otherwise it
/// calls the functions above, which are the ones that every other build has.
#[cfg(all(test, feature = "queue-rehearsal"))]
pub(in crate::jobs) mod clock {
    use super::real;
    use std::{sync::Mutex, time::Duration};
    use tokio::time::Instant;

    struct Ahead {
        skips: bool,
        by: Duration,
    }
    static AHEAD: Mutex<Ahead> = Mutex::new(Ahead {
        skips: false,
        by: Duration::ZERO,
    });
    pub fn skip_pauses(skips: bool) {
        AHEAD.lock().unwrap().skips = skips;
    }
    pub fn now() -> Instant {
        real::now() + AHEAD.lock().unwrap().by
    }
    pub async fn until(at: Instant) {
        let by = {
            let mut ahead = AHEAD.lock().unwrap();
            if ahead.skips {
                let left = at.saturating_duration_since(real::now() + ahead.by);
                ahead.by += left;
                return;
            }
            ahead.by
        };
        real::until(at - by).await;
    }
}

pub(super) fn client() -> Option<Client> {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .user_agent("Kamille/1.0")
        .build()
        .ok()
}
pub(super) async fn bounded(mut r: Response, limit: usize) -> Result<Value, ()> {
    let mut bytes = Vec::new();
    while let Some(c) = r.chunk().await.map_err(|_| ())? {
        if bytes.len() + c.len() > limit {
            return Err(());
        }
        bytes.extend_from_slice(&c);
    }
    serde_json::from_slice(&bytes).map_err(|_| ())
}
/// The person, the step and its data.
pub(super) const ACCESS: &str = "SELECT public.kamille_worker_hardcover_access($1,$2,$3)";
pub(super) async fn state(
    db: &PgPool,
    user: &str,
    op: &str,
    data: Value,
) -> sqlx::Result<Option<Value>> {
    let step = scalar(ACCESS).bind(user).bind(op).bind(data);
    step.fetch_one(db).await
}
pub(super) fn replacement(key: &Key, old: &Value, r: &Value) -> Option<(String, Value)> {
    let token = text(&r["access_token"])?;
    let (access, iv) = key.seal(token)?;
    let (refresh, nonce) = key.seal(text(&r["refresh_token"])?)?;
    let seconds = r["expires_in"]
        .as_i64()
        .filter(|x| (1..=i32::MAX as i64).contains(x))?;
    Some((
        token.to_owned(),
        json!({"id":old["id"],"old":old["iv"],"access":access,"iv":iv,
 "refresh":refresh,"nonce":nonce,"seconds":seconds,"type":text(&r["token_type"]).unwrap_or("Bearer"),
 "scope":text(&r["scope"]).unwrap_or("read:me:content read:library write:library write:reviews read:catalog")}),
    ))
}
pub(super) fn revoked(code: u16, r: &Value) -> bool {
    !matches!(code, 408 | 429)
        && !matches!(
            text(&r["error"]),
            Some("temporarily_unavailable" | "slow_down")
        )
        && (matches!(code, 400 | 401 | 403)
            || matches!(text(&r["error"]), Some("invalid_grant" | "invalid_client")))
}
pub(super) struct Session<'a> {
    db: &'a PgPool,
    user: &'a str,
    client: Client,
    next: Instant,
    credential: Option<String>,
    endpoint: String,
    search_shared: Option<bool>,
    /// The last new tokens that it has waited for.
    renewal: Option<Renewal>,
    /// Whether the last query was answered, with errors instead of data.
    pub(super) objected: bool,
}
impl<'a> Session<'a> {
    pub(super) fn new(db: &'a PgPool, user: &'a str) -> Result<Self, ()> {
        let client = client().ok_or(())?;
        Ok(Self {
            db,
            user,
            client,
            next: clock::now(),
            credential: None,
            search_shared: None,
            renewal: None,
            objected: false,
            endpoint: outside::service("https://api.hardcover.app/v1/graphql").into(),
        })
    }
    pub(super) fn library(db: &'a PgPool, user: &'a str, credential: &str) -> Result<Self, ()> {
        let mut session = Self::new(db, user)?;
        session.credential = Some(credential.to_owned());
        Ok(session)
    }
    #[cfg(all(test, feature = "queue-rehearsal"))]
    pub(super) fn fixture(&mut self, endpoint: String) {
        self.endpoint = endpoint;
    }
    pub(super) fn search_as(&mut self, shared: bool) {
        self.search_shared = Some(shared);
    }
    /// The access token, renewed if it ends soon or if Hardcover has just rejected it.
    async fn access(
        &mut self,
        rejected: Option<&str>,
        last: bool,
        catalog: bool,
    ) -> Result<(String, Option<String>), Error> {
        if self.search_shared == Some(true) {
            return Ok((settings::hardcover_catalog().ok_or(())?, None));
        }
        // Once more when the database has got other tokens meanwhile.
        for _ in 0..2 {
            let read = scalar(ACCESS).bind(self.user).bind("read").bind(json!({}));
            let (locked, tokens) = Locked::read(self.db, read).await?;
            let Some(tokens) = tokens else {
                if self.search_shared == Some(false)
                    || self.credential.is_some()
                    || !catalog
                    || rejected.is_some()
                {
                    return Err(Error::Unavailable);
                }
                return Ok((settings::hardcover_catalog().ok_or(())?, None));
            };
            if let Some(id) = self.credential.as_deref()
                && tokens["id"] != id
            {
                return Err(Error::Unavailable);
            }
            let iv = text(&tokens["iv"]).ok_or(())?;
            let (renewal, first) = match renewal::open(self.user, &tokens)? {
                Some(renewal) => {
                    drop(locked);
                    (renewal, false)
                }
                None => {
                    let same = rejected == Some(iv);
                    if !same && tokens["renew"] != true {
                        let key = Key::load().ok_or(())?;
                        let token = key.open(text(&tokens["access"]).ok_or(())?, iv);
                        return Ok((token.ok_or(())?, Some(iv.to_owned())));
                    }
                    if last {
                        drop(locked);
                        if same {
                            let data = json!({"id":tokens["id"],"old":iv});
                            state(self.db, self.user, "lost", data).await?.ok_or(())?;
                        }
                        return Err(Error::Unavailable);
                    }
                    let (db, client) = (self.db, &self.client);
                    (renewal::start(db, client, self.user, locked, tokens)?, true)
                }
            };
            self.renewal = Some(renewal.clone());
            if let Some(fresh) = renewal::token(renewal, first).await? {
                // Hardcover has rejected this one, too.
                if rejected == Some(fresh.iv.as_str()) {
                    return Err(Error::Unavailable);
                }
                return Ok((fresh.token, Some(fresh.iv)));
            }
        }
        Err(Error::Unavailable)
    }
    /// Waits for a save of new tokens that is still open. A job does this before it ends. A
    /// person who waits for a search does not.
    pub(super) async fn saved(&self) {
        if let Some(renewal) = self.renewal.clone() {
            renewal::over(renewal).await
        }
    }
    pub(super) async fn query(&mut self, q: &str, variables: Value) -> Result<Value, Error> {
        let catalog = q.trim_start().starts_with("query ");
        self.objected = false;
        clock::until(self.next).await;
        let (mut token, mut iv) = self.access(None, false, catalog).await?;
        for attempt in 0..2 {
            clock::until(self.next).await;
            self.next = clock::now() + PAUSE;
            let r = self
                .client
                .post(&self.endpoint)
                .bearer_auth(&token)
                .json(&json!({"query":q,"variables":variables}))
                .send()
                .await
                .map_err(|_| ())?;
            if r.status().as_u16() == 401 && iv.is_some() {
                (token, iv) = self.access(iv.as_deref(), attempt == 1, false).await?;
                continue;
            }
            if !r.status().is_success() {
                return Err(Error::Unavailable);
            }
            let mut body = bounded(r, 4 * 1024 * 1024).await?;
            if !body["data"].is_object()
                || (!body["errors"].is_null() && body["errors"] != json!([]))
            {
                self.objected = body["errors"].is_array();
                return Err(Error::Unavailable);
            }
            return Ok(body["data"].take());
        }
        Err(Error::Unavailable)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotate_both_tokens() {
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let mut response = json!({"access_token":"access","expires_in":500});
        assert!(replacement(&key, &Value::Null, &response).is_none());
        response["refresh_token"] = json!("next");
        let (_, out) = replacement(&key, &json!({"iv":"before"}), &response).unwrap();
        assert_eq!(out["old"], "before");
        assert_eq!(
            key.open(
                out["refresh"].as_str().unwrap(),
                out["nonce"].as_str().unwrap()
            )
            .unwrap(),
            "next"
        );
        assert_ne!(out["access"], "access");
    }
    #[test]
    fn transient_errors_do_not_disconnect() {
        assert!(revoked(400, &json!({"error":"invalid_grant"})));
        assert!(!revoked(429, &Value::Null));
        assert!(!revoked(400, &json!({"error":"slow_down"})));
        assert!(!revoked(503, &Value::Null));
    }
}
