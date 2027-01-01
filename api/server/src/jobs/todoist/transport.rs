//! A sync always belongs to the credential and external account it started
//! with. No database connection or lock is held during network I/O.
use super::super::library_connection::{bounded, client, todoist_tokens};
use super::*;
use crate::{
    integration_key::Key,
    todoist_refresh::{Claim, HANDOVER, POLL, SETTLE, claim, turn},
};
use kamille_platform::{outside, settings};
use reqwest::Client;
use tokio::time::{Instant, sleep, timeout};

pub(super) struct Transport {
    client: Client,
    origin: String,
}
impl Transport {
    pub(super) fn new() -> Result<Self, ()> {
        Ok(Self {
            client: client().ok_or(())?,
            origin: outside::service("https://api.todoist.com").into(),
        })
    }
    #[cfg(feature = "queue-rehearsal")]
    pub(super) fn fixture(&mut self, origin: String) {
        self.origin = origin
    }
}
/// The stored access token and its nonce, unless it has to be refreshed.
fn usable(key: &Key, c: &Value, denied: Option<&str>) -> Result<Option<(String, String)>, ()> {
    let iv = text(&c["iv"]).ok_or(())?;
    if denied == Some(iv) || c["renew"] == true {
        return Ok(None);
    }
    let access = key.open(text(&c["access"]).ok_or(())?, iv).ok_or(())?;
    Ok(Some((access, iv.to_owned())))
}
impl Run<'_> {
    pub(super) async fn once(&self, op: &str, d: Value) -> Result<Value, ()> {
        let mut c = self.db.acquire().await.map_err(|_| ())?;
        self.step(&mut c, op, d).await
    }
    /// Without the writer login no request of this process refreshes a token.
    async fn claim(&self, held: &mut Claim, c: &Value) -> Result<bool, ()> {
        let Some(writer) = &self.writer else {
            return Ok(true);
        };
        let id = text(&self.grant["credential"]).ok_or(())?;
        let id = id.parse::<Uuid>().map_err(|_| ())?;
        let version = text(&c["nonce"]).ok_or(())?;
        let claimed = claim(writer, self.user, held, id, version).await;
        Ok(claimed.unwrap_or(false))
    }
    /// The token that another process saved in place of `sent`.
    async fn newer(
        &self,
        key: &Key,
        sent: &Value,
        denied: Option<&str>,
        wait: Duration,
    ) -> Option<(String, String)> {
        let end = Instant::now() + wait;
        while Instant::now() < end {
            sleep(POLL).await;
            if let Ok(latest) = self.once("access", json!({})).await
                && latest["nonce"] != sent["nonce"]
                && let Ok(Some(found)) = usable(key, &latest, denied)
            {
                return Some(found);
            }
        }
        None
    }
    pub(super) async fn access(&self, denied: Option<&str>) -> Result<(String, String), ()> {
        let key = Key::load().ok_or(())?;
        let c = self.once("access", json!({})).await?;
        if let Some(found) = usable(&key, &c, denied)? {
            return Ok(found);
        }
        let wait = async {
            let mut held = turn(self.user).await;
            loop {
                let c = self.once("access", json!({})).await?;
                if let Some(found) = usable(&key, &c, denied)? {
                    return Ok(Err(found));
                }
                if c["refresh"].is_null() {
                    self.once("lost", json!({"old":c["iv"]})).await?;
                    return Err(());
                }
                if self.claim(&mut held, &c).await? {
                    return Ok(Ok((held, c)));
                }
                sleep(POLL).await;
            }
        };
        // Someone else may have refreshed it while this waited.
        let (_held, c) = match timeout(Duration::from_secs(18), wait)
            .await
            .map_err(|_| ())??
        {
            Ok(turn) => turn,
            Err(found) => return Ok(found),
        };
        let refresh = key
            .open(text(&c["refresh"]).ok_or(())?, text(&c["nonce"]).ok_or(())?)
            .ok_or(())?;
        let (id, secret) = settings::credentials("todoist").ok_or(())?;
        let res = self
            .http
            .client
            .post(format!("{}/oauth/access_token", self.http.origin))
            .form(&[
                ("grant_type", "refresh_token"),
                ("client_id", &id),
                ("client_secret", &secret),
                ("refresh_token", &refresh),
            ])
            .send()
            .await
            .map_err(|_| ())?;
        let status = res.status();
        let body = bounded(res, 65536).await.ok_or(())?;
        if !status.is_success() {
            if status.as_u16() == 400 && body["error"] == "invalid_grant" {
                if let Some(found) = self.newer(&key, &c, denied, SETTLE).await {
                    return Ok(found);
                }
                self.once("lost", json!({"old":c["iv"]})).await?;
            }
            return Err(());
        }
        let mut save = todoist_tokens(&key, &body).ok_or(())?;
        // Another process sent this refresh token too and received the next one.
        // Use what it saves, never the old one again.
        if save["refresh"].is_null() {
            let found = self.newer(&key, &c, denied, HANDOVER).await;
            if found.is_none() {
                tracing::warn!("Todoist refresh token was already used and no new one was saved");
            }
            return found.ok_or(());
        }
        // The previous token is spent, so do not give up on a busy database.
        save["old"] = c["iv"].clone();
        for _ in 0..4 {
            if self.once("renew", save.clone()).await.is_ok() {
                let access = text(&body["access_token"]).ok_or(())?;
                return Ok((access.to_owned(), text(&save["iv"]).ok_or(())?.to_owned()));
            }
            sleep(SETTLE).await;
            let Ok(latest) = self.once("access", json!({})).await else {
                continue;
            };
            if latest["nonce"] != c["nonce"] {
                return usable(&key, &latest, denied)?.ok_or(());
            }
            // The access token may have changed beside the same refresh token.
            save["old"] = latest["iv"].clone();
        }
        tracing::warn!("Todoist sent a new token but it could not be saved");
        Err(())
    }
    pub(super) async fn request(&self, form: &[(&str, String)]) -> Result<Value, ()> {
        let mut denied = None;
        for _ in 0..2 {
            let (token, iv) = self.access(denied.as_deref()).await?;
            let req = if form.is_empty() {
                self.http
                    .client
                    .get(format!("{}/api/v1/tasks/completed/stats", self.http.origin))
            } else {
                self.http
                    .client
                    .post(format!("{}/api/v1/sync", self.http.origin))
                    .form(form)
            };
            let res = req.bearer_auth(token).send().await.map_err(|_| ())?;
            if res.status().as_u16() == 401 {
                if denied.is_some() {
                    let mut c = self.db.acquire().await.map_err(|_| ())?;
                    self.step(&mut c, "lost", json!({"old":iv})).await?;
                    return Err(());
                }
                denied = Some(iv);
                continue;
            }
            if !res.status().is_success() {
                return Err(());
            }
            return bounded(res, 32 * 1024 * 1024)
                .await
                .filter(Value::is_object)
                .ok_or(());
        }
        Err(())
    }
    pub(super) async fn read(&self, token: &str) -> Result<Value, ()> {
        let v = self
            .request(&[
                ("sync_token", token.to_owned()),
                (
                    "resource_types",
                    json!([
                        "projects",
                        "sections",
                        "labels",
                        "filters",
                        "view_options",
                        "items",
                        "notes",
                        "user_plan_limits",
                        "user"
                    ])
                    .to_string(),
                ),
            ])
            .await?;
        if text(&v["sync_token"]).is_none()
            || (!self.grant["profile"].is_null()
                && (token == "*" || v["full_sync"] == true || !v["user"].is_null())
                && remote_id(&v["user"]["id"]).as_deref() != text(&self.grant["profile"]))
        {
            return Err(());
        }
        if token == "*"
            && (v["full_sync"] != true
                || ["items", "labels", "projects", "sections"]
                    .iter()
                    .any(|k| !v[k].is_array()))
        {
            return Err(());
        }
        Ok(v)
    }
}
