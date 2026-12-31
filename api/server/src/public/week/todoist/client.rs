//! Todoist transport. Sync commands carry a stable UUID across a single
//! authorization retry. Token exchange is never retried automatically, and no
//! database connection or lock is held while Todoist answers it.
use crate::{database::PREPARE, public::crypto::Key};
use kamille_api::todoist_refresh::{Claim, SETTLE, turn};
use reqwest::{Client, RequestBuilder, StatusCode, redirect::Policy};
use serde_json::{Value, json};
use sqlx::{PgExecutor, PgPool};
use std::{sync::OnceLock, time::Duration};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::public) enum Error {
    Reconnect,
    Refused,
    Gone,
    Unreachable,
}
use Error::*;
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Unreachable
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
                .https_only(true)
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
        let env = |name| {
            std::env::var(name)
                .ok()
                .filter(|value| !value.is_empty())
                .ok_or(Unreachable)
        };
        Ok(Self {
            http: transport()?.clone(),
            url: "https://api.todoist.com/oauth/access_token".into(),
            id: env("TODOIST_CLIENT_ID")?,
            secret: env("TODOIST_CLIENT_SECRET")?,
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

/// The credential as the database has it. Its nonce changes with every token.
struct Stored {
    token: Token,
    version: String,
    valid: bool,
    data: Value,
}

async fn credential(
    db: impl PgExecutor<'_>,
    user: &str,
    operation: Uuid,
) -> sqlx::Result<Option<Value>> {
    sqlx::query_scalar("SELECT public.kamille_api_todoist_credential($1,$2)")
        .bind(user)
        .bind(operation)
        .persistent(*PREPARE)
        .fetch_one(db)
        .await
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
        let version = data["iv"].as_str().ok_or(Reconnect)?.to_owned();
        let access = key
            .open(data["access"].as_str().ok_or(Reconnect)?, &version)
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
            version,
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

/// Claim the refresh of one stored token, so that no other API process sends it
/// too. The database accepts each claim once. A process claims two slots of time,
/// which outlast the request, and may try again itself while they last.
async fn claim(
    pool: &PgPool,
    user: &str,
    held: &mut Claim,
    stored: &Stored,
) -> Result<bool, Error> {
    const SLOT: i64 = 20;
    let slot = chrono::Utc::now().timestamp() / SLOT;
    let version = &stored.version;
    let first = if held.version == *version {
        slot.max(held.until / SLOT)
    } else {
        slot
    };
    let mut tx = pool.begin().await?;
    for n in first..slot + 2 {
        let name = format!("todoist-refresh:{}:{version}:{n}", stored.token.id);
        let operation = Uuid::new_v5(&Uuid::NAMESPACE_OID, name.as_bytes());
        match credential(&mut *tx, user, operation).await {
            Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("K0001") => {
                return Ok(false);
            }
            result => result?,
        };
    }
    tx.commit().await?;
    *held = Claim {
        version: version.clone(),
        until: (slot + 2) * SLOT,
    };
    Ok(true)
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
                if claim(&pool, &user, &mut held, &stored).await? {
                    return Ok::<_, Error>(Ok((held, stored.version, refresh, provider)));
                }
                sleep(Duration::from_millis(250)).await;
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
        if matches!(reply, Err(Reconnect)) {
            // A sync job in another process may have just used this token.
            sleep(SETTLE).await;
            if let Ok(latest) = Stored::read(&pool, &user, &key, old).await
                && latest.version != version
                && latest.usable(old)
            {
                return Ok(latest.token);
            }
        }
        let (access, save) = rotation(&key, &reply?)?;
        // The previous token may be spent, so do not give up on a busy database.
        for _ in 0..12 {
            match Self::store(&pool, &user, &key, old, &version, &access, &save).await {
                Err(Unreachable) => sleep(Duration::from_millis(250)).await,
                result => return result,
            }
        }
        Err(Unreachable)
    }
    /// Save the new token only while the one it replaces is still stored.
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
                c.post("https://api.todoist.com/api/v1/sync")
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
    #[test]
    fn commands_require_the_same_acknowledgement() {
        let reply = json!({"sync_status":{"a":"ok","b":{"http_code":400},"c":{"http_code":400,"error_extra":{"retry_after":5}}}});
        assert_eq!(outcome(&reply, "a"), Ok(()));
        assert_eq!(outcome(&reply, "b"), Err(Refused));
        assert_eq!(outcome(&reply, "c"), Err(Unreachable));
        assert_eq!(outcome(&reply, "d"), Err(Unreachable));
    }
}
