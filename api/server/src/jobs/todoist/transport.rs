//! A sync always belongs to the credential and external account it started
//! with. No database connection or lock is held during network I/O.
use super::super::library_connection::{bounded, client, todoist_tokens};
use super::*;
use crate::{
    integration_key::Key,
    todoist_refresh::{SETTLE, turn},
};
use reqwest::Client;
use tokio::time::{sleep, timeout};

pub(super) struct Transport {
    client: Client,
    origin: String,
}
impl Transport {
    pub(super) fn new() -> Result<Self, ()> {
        Ok(Self {
            client: client().ok_or(())?,
            origin: "https://api.todoist.com".into(),
        })
    }
    #[cfg(all(test, feature = "queue-rehearsal"))]
    pub(super) fn fixture(&mut self, origin: String) {
        self.origin = origin
    }
}
impl Run<'_> {
    pub(super) async fn once(&self, op: &str, d: Value) -> Result<Value, ()> {
        let mut c = self.db.acquire().await.map_err(|_| ())?;
        self.step(&mut c, op, d).await
    }
    pub(super) async fn access(&self, denied: Option<&str>) -> Result<(String, String), ()> {
        let key = Key::load().ok_or(())?;
        let usable = |c: &Value, denied: Option<&str>| {
            let iv = text(&c["iv"]).ok_or(())?;
            if denied == Some(iv) || c["renew"] == true {
                return Ok(None);
            }
            let access = key.open(text(&c["access"]).ok_or(())?, iv).ok_or(())?;
            Ok(Some((access, iv.to_owned())))
        };
        if let Some(found) = usable(&self.once("access", json!({})).await?, denied)? {
            return Ok(found);
        }
        let _turn = timeout(Duration::from_secs(18), turn(self.user))
            .await
            .map_err(|_| ())?;
        let c = self.once("access", json!({})).await?;
        if let Some(found) = usable(&c, denied)? {
            return Ok(found);
        }
        let iv = text(&c["iv"]).ok_or(())?;
        if c["refresh"].is_null() {
            self.once("lost", json!({"old":iv})).await?;
            return Err(());
        }
        let refresh = key
            .open(text(&c["refresh"]).ok_or(())?, text(&c["nonce"]).ok_or(())?)
            .ok_or(())?;
        let env = |name| std::env::var(name).map_err(|_| ());
        let res = self
            .http
            .client
            .post(format!("{}/oauth/access_token", self.http.origin))
            .form(&[
                ("grant_type", "refresh_token"),
                ("client_id", &env("TODOIST_CLIENT_ID")?),
                ("client_secret", &env("TODOIST_CLIENT_SECRET")?),
                ("refresh_token", &refresh),
            ])
            .send()
            .await
            .map_err(|_| ())?;
        let status = res.status();
        let body = bounded(res, 65536).await.ok_or(())?;
        if !status.is_success() {
            if status.as_u16() == 400 && body["error"] == "invalid_grant" {
                // A request in another process may have just used this token.
                sleep(SETTLE).await;
                let latest = self.once("access", json!({})).await?;
                if latest["iv"] != c["iv"]
                    && let Some(found) = usable(&latest, denied)?
                {
                    return Ok(found);
                }
                self.once("lost", json!({"old":iv})).await?;
            }
            return Err(());
        }
        let mut save = todoist_tokens(&key, &body).ok_or(())?;
        if save["refresh"].is_null() {
            save["refresh"] = c["refresh"].clone();
            save["nonce"] = c["nonce"].clone();
        }
        save["old"] = json!(iv);
        let next = text(&save["iv"]).ok_or(())?.to_owned();
        // The previous token may be spent, so do not give up on a busy database.
        for attempt in 0.. {
            match self.once("renew", save.clone()).await {
                Err(()) if attempt < 3 => sleep(SETTLE).await,
                result => {
                    result?;
                    break;
                }
            }
        }
        Ok((text(&body["access_token"]).ok_or(())?.to_owned(), next))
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
