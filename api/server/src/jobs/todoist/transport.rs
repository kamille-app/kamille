//! A sync always belongs to the credential and external account it started
//! with. Only token rotation holds database locks during network I/O.
use super::super::library_connection::{bounded, client, todoist_tokens};
use super::*;
use crate::integration_key::Key;
use reqwest::Client;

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
    async fn access(&self, denied: Option<&str>) -> Result<(String, String), ()> {
        let mut tx = self.db.begin().await.map_err(|_| ())?;
        let c = self.step(&mut tx, "access", json!({})).await?;
        let key = Key::load().ok_or(())?;
        let iv = text(&c["iv"]).ok_or(())?;
        if denied != Some(iv) && c["renew"] != true {
            return Ok((
                key.open(text(&c["access"]).ok_or(())?, iv).ok_or(())?,
                iv.to_owned(),
            ));
        }
        if c["refresh"].is_null() {
            self.step(&mut tx, "lost", json!({"old":iv})).await?;
            tx.commit().await.map_err(|_| ())?;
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
                self.step(&mut tx, "lost", json!({"old":iv})).await?;
                tx.commit().await.map_err(|_| ())?;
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
        self.step(&mut tx, "renew", save).await?;
        tx.commit().await.map_err(|_| ())?;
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
