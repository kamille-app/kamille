//! Keep the row lock through refresh. Hardcover invalidates a token family
//! if a spent refresh token is presented again.
use super::text;
use crate::integration_key::Key;
use kamille_platform::{catalogue::Error, outside, settings};
use reqwest::{Client, Response};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use std::time::Duration;
use tokio::time::Instant;

/// Hardcover allows one request a second for each person.
const PAUSE: Duration = Duration::from_millis(1100);

#[cfg(not(all(test, feature = "queue-rehearsal")))]
mod clock {
    use tokio::time::Instant;
    pub fn now() -> Instant {
        Instant::now()
    }
    pub async fn until(at: Instant) {
        tokio::time::sleep_until(at).await;
    }
}
/// A test can let the pauses end at once. This clock is then ahead by all of them, so who
/// reads it still sees each pause in full, and one that is left out is missing.
#[cfg(all(test, feature = "queue-rehearsal"))]
pub(in crate::jobs) mod clock {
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
        Instant::now() + AHEAD.lock().unwrap().by
    }
    pub async fn until(at: Instant) {
        let left = {
            let mut ahead = AHEAD.lock().unwrap();
            let left = at.saturating_duration_since(Instant::now() + ahead.by);
            if ahead.skips {
                ahead.by += left;
                return;
            }
            left
        };
        tokio::time::sleep(left).await;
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
async fn state(
    c: &mut PgConnection,
    user: &str,
    op: &str,
    d: Value,
) -> Result<Option<Value>, Error> {
    Ok(
        sqlx::query_scalar("SELECT public.kamille_worker_hardcover_access($1,$2,$3)")
            .bind(user)
            .bind(op)
            .bind(d)
            .fetch_one(c)
            .await?,
    )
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
fn revoked(code: u16, r: &Value) -> bool {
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
    async fn access(
        &self,
        rejected: Option<&str>,
        last: bool,
        catalog: bool,
    ) -> Result<(String, Option<String>), Error> {
        if self.search_shared == Some(true) {
            return Ok((settings::hardcover_catalog().ok_or(())?, None));
        }
        let mut tx = self.db.begin().await?;
        let Some(d) = state(&mut tx, self.user, "read", json!({})).await? else {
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
            && d["id"] != id
        {
            return Err(Error::Unavailable);
        }
        let key = Key::load().ok_or(())?;
        let iv = text(&d["iv"]).ok_or(())?;
        let same = rejected == Some(iv);
        if !same && d["renew"] != true {
            return Ok((
                key.open(text(&d["access"]).ok_or(())?, iv).ok_or(())?,
                Some(iv.to_owned()),
            ));
        }
        if !last {
            let refresh = key
                .open(text(&d["refresh"]).ok_or(())?, text(&d["nonce"]).ok_or(())?)
                .ok_or(())?;
            let (id, secret) = settings::credentials("hardcover").ok_or(())?;
            let response = self
                .client
                .post(outside::service("https://api.hardcover.app/oauth2/token"))
                .basic_auth(id, Some(secret))
                .form(&[("grant_type", "refresh_token"), ("refresh_token", &refresh)])
                .send()
                .await
                .map_err(|_| ())?;
            let code = response.status().as_u16();
            let r = bounded(response, 65536).await.unwrap_or_default();
            if (200..300).contains(&code) {
                if let Some((token, update)) = replacement(&key, &d, &r) {
                    let new_iv = update["iv"].as_str().ok_or(())?.to_owned();
                    state(&mut tx, self.user, "renew", update)
                        .await?
                        .ok_or(())?;
                    tx.commit().await?;
                    return Ok((token, Some(new_iv)));
                }
            } else if !revoked(code, &r) {
                return Err(Error::Unavailable);
            }
        }
        if same || !last {
            state(&mut tx, self.user, "lost", json!({"id":d["id"],"old":iv}))
                .await?
                .ok_or(())?;
            tx.commit().await?;
        }
        Err(Error::Unavailable)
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
