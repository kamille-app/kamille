//! Sequential polling with an app-wide rate limit and interrupted disconnect recovery.
mod connection;
mod project;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod tokens;
use crate::{identity::notification_email, integration_key::Key};
use kamille_platform::settings;
use project::{instant, project, text, window};
use reqwest::{Client, Response};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use std::time::Duration;
use uuid::Uuid;
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Error {
    Failed,
    Rate,
    Auth,
    Stale,
}
type Result<T> = std::result::Result<T, Error>;
impl From<reqwest::Error> for Error {
    fn from(_: reqwest::Error) -> Self {
        Self::Failed
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Failed
    }
}
struct Provider {
    client: Client,
    base: String,
    id: String,
    secret: String,
    key: Key,
}
async fn read(mut r: Response) -> Result<Value> {
    let mut buf = vec![];
    while let Some(chunk) = r.chunk().await? {
        if buf.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err(Error::Failed);
        }
        buf.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&buf).map_err(|_| Error::Failed)
}
fn body(v: Value) -> Value {
    let weight = v["weight_kilogram"].as_f64();
    let height = v["height_meter"].as_f64();
    let hr = v["max_heart_rate"].as_f64();
    let mut items = vec![];
    for (name, kind, unit, value) in [
        ("Weight", "weight", "kg", weight),
        ("Height", "length", "cm", height.map(|n| n * 100.)),
        ("Max heart rate", "custom", "bpm", hr),
    ] {
        if let Some(n) = value.filter(|n| *n > 0. && *n < 99999.) {
            items.push(json!({"name":name,"kind":kind,"value":n,"unit":unit}))
        }
    }
    json!({"items":items,"snapshot":{"heightMeter":height,"weightKilogram":weight,"maxHeartRate":hr}})
}
async fn call(c: &mut PgConnection, account: Uuid, op: &str, data: Value) -> Result<Value> {
    sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_whoop($1,$2,$3)")
        .bind(account)
        .bind(op)
        .bind(data)
        .fetch_one(c)
        .await?
        .ok_or(Error::Stale)
}
struct Run<'a> {
    db: &'a PgPool,
    api: &'a Provider,
    account: Uuid,
    claim: Value,
    access: String,
}
impl Run<'_> {
    fn packet(&self, mut data: Value) -> Value {
        data.as_object_mut()
            .unwrap()
            .extend(self.claim.as_object().unwrap().clone());
        data
    }
    async fn step(&self, op: &str, data: Value) -> Result<Value> {
        let mut c = self.db.acquire().await?;
        call(&mut c, self.account, op, self.packet(data)).await
    }
    async fn token(&self, rejected: Option<&str>) -> Result<String> {
        let mut tx = self.db.begin().await?;
        let v = call(&mut tx, self.account, "read", self.claim.clone()).await?;
        let key = &self.api.key;
        let open = |k: &str, iv: &str| {
            key.open(
                text(&v[k]).ok_or(Error::Auth)?,
                text(&v[iv]).ok_or(Error::Auth)?,
            )
            .ok_or(Error::Failed)
        };
        if v["fresh"] == true {
            let token = open("access", "iv")?;
            if Some(token.as_str()) != rejected {
                return Ok(token);
            }
        }
        let refresh = open("refresh", "nonce")?;
        let t = self.api.refresh(&refresh).await?;
        let mut update = self.api.seal(&t)?;
        update["old"] = v["iv"].clone();
        call(&mut tx, self.account, "renew", self.packet(update)).await?;
        let token = text(&t["access_token"]).ok_or(Error::Auth)?;
        tx.commit().await?;
        Ok(token.to_owned())
    }
    async fn get(&mut self, path: &str, params: &[(&str, &str)]) -> Result<Value> {
        for i in 0..2 {
            let response = self
                .api
                .client
                .get(format!("{}/developer/v2/{path}", self.api.base))
                .query(params)
                .bearer_auth(&self.access)
                .send()
                .await?;
            match response.status().as_u16() {
                401 if i == 0 => self.access = self.token(Some(&self.access)).await?,
                404 if path == "user/measurement/body" => return Ok(Value::Null),
                429 => return Err(Error::Rate),
                200..=299 => return read(response).await,
                _ => return Err(Error::Failed),
            }
        }
        Err(Error::Failed)
    }
    async fn pages(&mut self, path: &str, w: &Value) -> Result<Vec<Value>> {
        let mut result = vec![];
        let mut next = None::<String>;
        for _ in 0..40 {
            let mut params = vec![
                ("limit", "25"),
                ("start", text(&w["start"]).ok_or(Error::Failed)?),
            ];
            if let Some(end) = text(&w["end"]) {
                params.push(("end", end))
            }
            if let Some(token) = next.as_deref() {
                params.push(("nextToken", token))
            }
            let mut page = self.get(path, &params).await?;
            let records = page["records"].as_array_mut().ok_or(Error::Failed)?;
            if records.len() > 25 {
                return Err(Error::Failed);
            }
            result.append(records);
            next = text(&page["next_token"])
                .or_else(|| text(&page["nextToken"]))
                .map(String::from);
            if next.is_none() {
                return Ok(result);
            }
        }
        Err(Error::Failed)
    }
    async fn sync(&mut self) -> Result<()> {
        self.access = self.token(None).await?;
        let now = instant(&self.claim["now"]).ok_or(Error::Failed)?;
        let w = window(&self.claim["cursor"], now, instant(&self.claim["synced"]));
        let packets = [
            self.pages("cycle", &w).await?,
            self.pages("activity/sleep", &w).await?,
            self.pages("recovery", &w).await?,
            self.pages("activity/workout", &w).await?,
        ];
        let existing = self.step("ranges", json!({"start":w["start"]})).await?;
        let (days, skipped) = project(packets, existing.as_array().ok_or(Error::Failed)?, now);
        let measures = body(self.get("user/measurement/body", &[]).await?);
        self.step(
            "save",
            json!({"days":days,"skipped":skipped,"body":measures,"next":w["next"]}),
        )
        .await?;
        Ok(())
    }
    async fn erase(&self) -> Result<()> {
        if let Ok(access) = self.token(None).await {
            for attempt in 0..2 {
                self.step("read", json!({})).await?;
                let response = self
                    .api
                    .client
                    .delete(format!("{}/developer/v2/user/access", self.api.base))
                    .bearer_auth(&access)
                    .timeout(Duration::from_secs(8))
                    .send()
                    .await;
                if response.is_ok_and(|r| !r.status().is_server_error()) || attempt == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
        self.step("erase", json!({})).await?;
        Ok(())
    }
    async fn fail(&self, e: Error) -> Result<()> {
        let code = match e {
            Error::Auth => "auth",
            Error::Rate => "rate",
            Error::Stale => return Ok(()),
            _ => "failure",
        };
        let result = self.step("error", json!({"code":code})).await?;
        if let Some(to) = text(&result["to"]) {
            let _ = notification_email(
                to,
                "Whoop sync failed",
                "Kamille could not sync Whoop. Check the connection and try again.",
                "View connections",
                &format!("{}/dashboard/integrations", crate::origin::public()),
            )
            .await;
        }
        Ok(())
    }
}
fn counts() -> Value {
    json!({"checked":0,"failed":0,"synced":0,"deferred":0,"busy":0})
}
/// How long one scheduled run may take.
const RUN: Duration = Duration::from_secs(720);
async fn run(db: &PgPool, api: &Provider, time: Duration) -> Result<Value> {
    let mut summary = counts();
    let targets = sqlx::query_as::<_, (Uuid, Option<String>)>(
        "SELECT * FROM public.kamille_worker_whoop_targets()",
    )
    .fetch_all(db)
    .await?;
    let mut limited = false;
    let mut problems = vec![];
    for (account, mark) in targets {
        let mut job = Run {
            db,
            api,
            account,
            claim: json!({"mark":mark}),
            access: String::new(),
        };
        if mark.is_some() {
            if let Err(e) = job.erase().await
                && e != Error::Stale
                && job
                    .step("retry", json!({}))
                    .await
                    .ok()
                    .and_then(|r| r.as_i64())
                    .unwrap_or(3)
                    >= 3
            {
                super::record_problem(db, "whoop-poll").await
            }
            continue;
        }
        summary["checked"] = json!(summary["checked"].as_u64().unwrap() + 1);
        let k = if limited {
            "deferred"
        } else {
            match job.step("start", json!({})).await {
                Err(Error::Stale) => "busy",
                Err(e) => return Err(e),
                Ok(claim) => {
                    job.claim = claim;
                    match tokio::time::timeout(time, job.sync())
                        .await
                        .unwrap_or(Err(Error::Failed))
                    {
                        Ok(()) => "synced",
                        Err(e) => {
                            limited = e == Error::Rate;
                            if !limited
                                && e != Error::Stale
                                && let Ok(id) = serde_json::from_value(job.claim["run"].clone())
                            {
                                problems.push(id)
                            }
                            if let Err(err) = job.fail(e).await
                                && err != Error::Stale
                            {
                                return Err(err);
                            }
                            "failed"
                        }
                    }
                }
            }
        };
        summary[k] = json!(summary[k].as_u64().unwrap() + 1);
    }
    super::poll_problem(db, "whoop", problems)
        .await
        .map_err(|_| Error::Failed)?;
    Ok(summary)
}
fn configured() -> std::result::Result<Option<Provider>, ()> {
    let Some((id, secret)) = settings::credentials("whoop") else {
        return Ok(None);
    };
    let api = Provider {
        client: Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| ())?,
        base: kamille_platform::outside::service("https://api.prod.whoop.com").into(),
        id,
        secret,
        key: Key::load().ok_or(())?,
    };
    Ok(Some(api))
}
pub(super) async fn poll(db: &PgPool) -> std::result::Result<Value, ()> {
    let Some(api) = configured()? else {
        return Ok(counts());
    };
    run(db, &api, RUN).await.map_err(|_| ())
}
pub(super) async fn drain(db: &PgPool, link: bool) -> std::result::Result<bool, ()> {
    connection::drain(db, link).await.map_err(|_| ())
}

impl Provider {
    async fn refresh(&self, refresh: &str) -> Result<Value> {
        let response = self
            .client
            .post(format!("{}/oauth/oauth2/token", self.base))
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh),
                ("client_id", &self.id),
                ("client_secret", &self.secret),
                ("scope", "offline"),
            ])
            .send()
            .await?;
        match response.status().as_u16() {
            200..=299 => (),
            429 => return Err(Error::Rate),
            400..=499 => return Err(Error::Auth),
            _ => return Err(Error::Failed),
        }
        let t = read(response).await?;

        Ok(t)
    }
    fn seal(&self, t: &Value) -> Result<Value> {
        let key = &self.key;
        let token = text(&t["access_token"]).ok_or(Error::Auth)?;
        let (access, iv) = key.seal(token).ok_or(Error::Failed)?;
        let (refresh, nonce) = key
            .seal(text(&t["refresh_token"]).ok_or(Error::Auth)?)
            .ok_or(Error::Failed)?;
        let seconds = t["expires_in"]
            .as_i64()
            .filter(|x| (1..=i32::MAX as i64).contains(x))
            .ok_or(Error::Auth)?;
        Ok(
            json!({"access":access,"iv":iv,"refresh":refresh,"nonce":nonce,
 "seconds":seconds,"type":text(&t["token_type"]).unwrap_or("bearer"),"scope":text(&t["scope"]).unwrap_or("read:recovery read:cycles read:workout read:sleep read:profile read:body_measurement offline")}),
        )
    }
}
