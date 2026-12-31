//! Todoist transport. Sync commands carry a stable UUID across a single
//! authorization retry. Token exchange is never retried automatically.
use crate::{database::PREPARE, public::crypto::Key};
use reqwest::{Client, RequestBuilder, StatusCode, redirect::Policy};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{sync::OnceLock, time::Duration};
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

pub(in crate::public) struct Token {
    pub(in crate::public) id: Uuid,
    pub(in crate::public) account: Uuid,
    pub(in crate::public) activity_days: Option<i64>,
    access: String,
}

impl Token {
    pub(in crate::public) async fn load(
        pool: &PgPool,
        user: &str,
        old: Option<&Self>,
    ) -> Result<Self, Error> {
        let key = Key::load().ok_or(Unreachable)?;
        let mut tx = pool.begin().await?;
        let data = sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_api_todoist_credential($1,$2)",
        )
        .bind(user)
        .bind(Uuid::new_v4())
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await?
        .ok_or(Reconnect)?;
        let id = data["credential"]
            .as_str()
            .and_then(crate::parse_uuid)
            .ok_or(Reconnect)?;
        let account = data["account"]
            .as_str()
            .and_then(crate::parse_uuid)
            .ok_or(Reconnect)?;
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
        let mut result = Self {
            id,
            account,
            access,
            activity_days: data["activityDays"]
                .as_i64()
                .filter(|d| *d > 0 && *d <= 36500),
        };
        if data["valid"] != true || old.is_some_and(|prior| prior.access == result.access) {
            let refresh = key
                .open(
                    data["refresh"].as_str().ok_or(Reconnect)?,
                    data["nonce"].as_str().ok_or(Reconnect)?,
                )
                .filter(|s| !s.is_empty())
                .ok_or(Reconnect)?;
            let client = std::env::var("TODOIST_CLIENT_ID").map_err(|_| Unreachable)?;
            let secret = std::env::var("TODOIST_CLIENT_SECRET").map_err(|_| Unreachable)?;
            if client.is_empty() || secret.is_empty() {
                return Err(Unreachable);
            }
            let token = response(
                transport()?
                    .post("https://api.todoist.com/oauth/access_token")
                    .form(&[
                        ("grant_type", "refresh_token"),
                        ("client_id", client.as_str()),
                        ("client_secret", &secret),
                        ("refresh_token", &refresh),
                    ]),
                true,
            )
            .await?;
            let (new, save) = rotation(&key, &token)?;
            let updated = sqlx::query_scalar::<_, bool>(
                "SELECT public.kamille_api_todoist_refresh($1,$2,$3,$4)",
            )
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(id)
            .bind(save)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await?;
            if !updated {
                return Err(Reconnect);
            }
            result.access = new;
        }
        tx.commit().await?;
        Ok(result)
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
