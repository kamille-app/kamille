//! Todoist transport. Sync commands carry a stable UUID across a single
//! authorization retry. Token exchange is never retried automatically, and no
//! database connection or lock is held while Todoist answers it.
use crate::{database::PREPARE, public::crypto::Key};
use kamille_api::todoist_refresh::{HANDOVER, POLL, SETTLE, claim, credential, turn};
use kamille_platform::{
    database::{BUSY, state},
    outside, settings,
};
use reqwest::{Client, RequestBuilder, StatusCode, redirect::Policy};
use serde_json::{Value, json};
use sqlx::{PgExecutor, PgPool};
use std::{sync::OnceLock, time::Duration};
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::public) enum Error {
    Reconnect,
    Refused,
    Gone,
    Unreachable,
    /// The database was busy.
    Waited,
}
use Error::*;
impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        match state(&error).as_deref() {
            Some(BUSY) => Waited,
            _ => Unreachable,
        }
    }
}
impl From<reqwest::Error> for Error {
    fn from(_: reqwest::Error) -> Self {
        Unreachable
    }
}

fn transport() -> Result<&'static Client, Error> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .redirect(Policy::none())
                // A stand-in on this machine has no certificate.
                .https_only(!cfg!(feature = "queue-rehearsal"))
                .connect_timeout(Duration::from_secs(4))
                .timeout(Duration::from_secs(12))
                .build()
                .ok()
        })
        .as_ref()
        .ok_or(Unreachable)
}

async fn response(req: RequestBuilder, refresh: bool) -> Result<Value, Error> {
    let mut response = req.send().await?;
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED
        || (refresh && status.is_client_error() && status != StatusCode::TOO_MANY_REQUESTS)
    {
        return Err(Reconnect);
    }
    if matches!(status.as_u16(), 400 | 413 | 422) && !response.headers().contains_key("retry-after")
    {
        return Err(Refused);
    }
    if status == StatusCode::NOT_FOUND {
        return Err(Gone);
    }
    if !status.is_success() {
        return Err(Unreachable);
    }
    if status == StatusCode::NO_CONTENT {
        return Ok(Value::Null);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
            return Err(Unreachable);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| Unreachable)
}

struct Provider {
    http: Client,
    url: String,
    id: String,
    secret: String,
}

impl Provider {
    fn configured() -> Result<Self, Error> {
        let (id, secret) = settings::credentials("todoist").ok_or(Unreachable)?;
        Ok(Self {
            http: transport()?.clone(),
            url: outside::service("https://api.todoist.com/oauth/access_token").into(),
            id,
            secret,
        })
    }
    async fn exchange(&self, refresh: &str) -> Result<Value, Error> {
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", &self.id),
            ("client_secret", &self.secret),
            ("refresh_token", refresh),
        ];
        response(self.http.post(&self.url).form(&form), true).await
    }
}

#[derive(Clone)]
pub(in crate::public) struct Token {
    pub(in crate::public) id: Uuid,
    pub(in crate::public) account: Uuid,
    pub(in crate::public) activity_days: Option<i64>,
    access: String,
}

/// The credential as the database has it. The nonce of the refresh token names it.
struct Stored {
    token: Token,
    version: String,
    valid: bool,
    data: Value,
}

impl Stored {
    async fn read(
        db: impl PgExecutor<'_>,
        user: &str,
        key: &Key,
        old: Option<&Token>,
    ) -> Result<Self, Error> {
        let data = credential(db, user, Uuid::new_v4())
            .await?
            .ok_or(Reconnect)?;
        let uuid = |name: &str| {
            data[name]
                .as_str()
                .and_then(crate::parse_uuid)
                .ok_or(Reconnect)
        };
        let (id, account) = (uuid("credential")?, uuid("account")?);
        if old.is_some_and(|prior| prior.id != id || prior.account != account) {
            return Err(Reconnect);
        }
        let access = key
            .open(
                data["access"].as_str().ok_or(Reconnect)?,
                data["iv"].as_str().ok_or(Reconnect)?,
            )
            .filter(|s| !s.is_empty())
            .ok_or(Unreachable)?;
        Ok(Self {
            token: Token {
                id,
                account,
                access,
                activity_days: data["activityDays"]
                    .as_i64()
                    .filter(|d| *d > 0 && *d <= 36500),
            },
            version: data["nonce"].as_str().unwrap_or_default().to_owned(),
            valid: data["valid"] == true,
            data,
        })
    }
    fn refresh(&self, key: &Key) -> Result<String, Error> {
        key.open(
            self.data["refresh"].as_str().ok_or(Reconnect)?,
            self.data["nonce"].as_str().ok_or(Reconnect)?,
        )
        .filter(|s| !s.is_empty())
        .ok_or(Reconnect)
    }
    fn usable(&self, old: Option<&Token>) -> bool {
        self.valid && old.is_none_or(|prior| prior.access != self.token.access)
    }
}

impl Token {
    pub(in crate::public) async fn load(
        pool: &PgPool,
        user: &str,
        old: Option<&Self>,
    ) -> Result<Self, Error> {
        Self::load_from(pool, user, old, Provider::configured).await
    }
    async fn load_from(
        pool: &PgPool,
        user: &str,
        old: Option<&Self>,
        provider: impl FnOnce() -> Result<Provider, Error>,
    ) -> Result<Self, Error> {
        let key = Key::load().ok_or(Unreachable)?;
        let stored = Stored::read(pool, user, &key, old).await?;
        if stored.usable(old) {
            return Ok(stored.token);
        }
        // A caller that leaves must not lose the token that Todoist sends.
        let task = Self::refresh(pool.clone(), user.to_owned(), old.cloned(), key, provider());
        tokio::spawn(task).await.map_err(|_| Unreachable)?
    }
    async fn refresh(
        pool: PgPool,
        user: String,
        old: Option<Self>,
        key: Key,
        provider: Result<Provider, Error>,
    ) -> Result<Self, Error> {
        let old = old.as_ref();
        let wait = async {
            let mut held = turn(&user).await;
            loop {
                let stored = Stored::read(&pool, &user, &key, old).await?;
                if stored.usable(old) {
                    return Ok(Err(stored.token));
                }
                let refresh = stored.refresh(&key)?;
                let provider = provider.as_ref().map_err(|e| *e)?;
                let (id, version) = (stored.token.id, stored.version);
                if claim(&pool, &user, &mut held, id, &version).await? {
                    return Ok::<_, Error>(Ok((held, version, refresh, provider)));
                }
                sleep(POLL).await;
            }
        };
        // Someone else may have refreshed it while this waited.
        let (_held, version, refresh, provider) = match timeout(Duration::from_secs(5), wait).await
        {
            Ok(Ok(Ok(turn))) => turn,
            Ok(Ok(Err(token))) => return Ok(token),
            Ok(Err(error)) => return Err(error),
            Err(_) => return Err(Unreachable),
        };
        let reply = provider.exchange(&refresh).await;
        // Another process may have sent this refresh token too. Then only one of
        // them received the next one. Use what it saves, never the old one again.
        let wait = match &reply {
            Err(Reconnect) => Some(SETTLE),
            Ok(token) if token["refresh_token"].is_null() => Some(HANDOVER),
            _ => None,
        };
        if let Some(wait) = wait {
            let end = Instant::now() + wait;
            while Instant::now() < end {
                sleep(POLL).await;
                if let Ok(latest) = Stored::read(&pool, &user, &key, old).await
                    && latest.version != version
                    && latest.usable(old)
                {
                    return Ok(latest.token);
                }
            }
            reply?;
            tracing::warn!("Todoist refresh token was already used and no new one was saved");
            return Err(Unreachable);
        }
        let (access, save) = rotation(&key, &reply?)?;
        // The previous token is spent, so do not give up on a busy database.
        for _ in 0..12 {
            match Self::store(&pool, &user, &key, old, &version, &access, &save).await {
                Err(Unreachable | Waited) => sleep(POLL).await,
                result => return result,
            }
        }
        tracing::warn!("Todoist sent a new token but it could not be saved");
        Err(Unreachable)
    }
    /// Save the new token while the refresh token it replaces is still stored,
    /// even if the access token beside it has changed.
    async fn store(
        pool: &PgPool,
        user: &str,
        key: &Key,
        old: Option<&Self>,
        version: &str,
        access: &str,
        save: &Value,
    ) -> Result<Self, Error> {
        let mut tx = pool.begin().await?;
        // This read locks the credential until the commit.
        let latest = Stored::read(&mut *tx, user, key, old).await?;
        if latest.version != version {
            return latest.usable(old).then_some(latest.token).ok_or(Reconnect);
        }
        let updated =
            sqlx::query_scalar::<_, bool>("SELECT public.kamille_api_todoist_refresh($1,$2,$3,$4)")
                .bind(user)
                .bind(Uuid::new_v4())
                .bind(latest.token.id)
                .bind(save)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await?;
        if !updated {
            return Err(Reconnect);
        }
        tx.commit().await?;
        Ok(Self {
            access: access.to_owned(),
            ..latest.token
        })
    }
    pub(in crate::public) async fn request(
        &mut self,
        pool: &PgPool,
        user: &str,
        build: impl Fn(&Client) -> RequestBuilder,
    ) -> Result<Value, Error> {
        let http = transport()?;
        let answer = response(build(http).bearer_auth(&self.access), false).await;
        if matches!(answer, Err(Reconnect)) {
            *self = Self::load(pool, user, Some(self)).await?;
            return response(build(http).bearer_auth(&self.access), false).await;
        }
        answer
    }
    pub(in crate::public) async fn command(
        &mut self,
        pool: &PgPool,
        user: &str,
        kind: &str,
        args: Value,
        id: Uuid,
    ) -> Result<(), Error> {
        let commands = json!([{"type":kind,"args":args,"uuid":id}]).to_string();
        let reply = self
            .request(pool, user, |c| {
                c.post(outside::service("https://api.todoist.com/api/v1/sync"))
                    .form(&[("commands", &commands)])
            })
            .await?;
        outcome(&reply, &id.to_string())
    }
}

pub(in crate::public) fn outcome(reply: &Value, id: &str) -> Result<(), Error> {
    let status = &reply["sync_status"][id];
    if status == "ok" {
        Ok(())
    } else if status["http_code"] == 404 {
        Err(Gone)
    } else if matches!(status["http_code"].as_u64(), Some(400 | 413 | 422))
        && status["error_extra"]["retry_after"].is_null()
    {
        Err(Refused)
    } else {
        Err(Unreachable)
    }
}

fn rotation(key: &Key, token: &Value) -> Result<(String, Value), Error> {
    let new = token["access_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Reconnect)?;
    let next = token["refresh_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Reconnect)?;
    let (access, iv) = key.seal(new).ok_or(Unreachable)?;
    let (refresh, nonce) = key.seal(next).ok_or(Unreachable)?;
    let expiry = token["expires_in"]
        .as_u64()
        .filter(|n| *n > 0)
        .unwrap_or(315360000)
        .min(315360000);
    Ok((
        new.to_owned(),
        json!({"access":access,"iv":iv,"refresh":refresh,"nonce":nonce,"expiry":expiry,
        "type":token["token_type"].as_str().unwrap_or("Bearer"),
        "scope":token["scope"].as_str().filter(|s|!s.is_empty()).unwrap_or("data:read_write,data:delete,project:delete")}),
    ))
}

#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
#[cfg(test)]
mod tests {
    use super::*;
    /// A build without the feature sends nothing unencrypted. A refused connection is another error.
    #[cfg(not(feature = "queue-rehearsal"))]
    #[tokio::test]
    async fn only_an_encrypted_address_is_asked() {
        let client = transport().ok().unwrap();
        let error = client.get("http://127.0.0.1:1/").send().await.unwrap_err();
        assert!(error.is_builder(), "{error:?}");
    }
    #[tokio::test]
    async fn a_busy_database_is_not_todoist() {
        // Nothing listens there, so the wait for a connection ends without one.
        let db = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(50))
            .connect_lazy("postgres://127.0.0.1:1/busy")
            .unwrap();
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let read = async || Stored::read(&db, "me", &key, None).await.err();
        assert_eq!(read().await, Some(Waited));
        db.close().await;
        assert_eq!(read().await, Some(Unreachable));
    }
    #[test]
    fn commands_require_the_same_acknowledgement() {
        let reply = json!({"sync_status":{"a":"ok","b":{"http_code":400},"c":{"http_code":400,"error_extra":{"retry_after":5}}}});
        assert_eq!(outcome(&reply, "a"), Ok(()));
        assert_eq!(outcome(&reply, "b"), Err(Refused));
        assert_eq!(outcome(&reply, "c"), Err(Unreachable));
        assert_eq!(outcome(&reply, "d"), Err(Unreachable));
    }
}
