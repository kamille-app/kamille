//! Sequential polling with an app-wide rate limit and interrupted disconnect recovery.
mod connection;
mod project;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod tokens;
use crate::{identity::notification_email, integration_key::Key};
use kamille_platform::{
    jobs::tokens::{Ended, Locked, Saved, Saves, renew},
    settings,
};
use project::{instant, project, text, window};
use reqwest::{Client, Response};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, postgres::PgArguments, query::QueryScalar};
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
const STEP: &str = "SELECT public.kamille_worker_whoop($1,$2,$3)";
type Statement = QueryScalar<'static, Postgres, Option<Value>, PgArguments>;
fn statement(account: Uuid, op: &'static str, data: Value) -> Statement {
    sqlx::query_scalar(STEP).bind(account).bind(op).bind(data)
}
async fn call(c: &mut PgConnection, account: Uuid, op: &'static str, data: Value) -> Result<Value> {
    let answer = statement(account, op, data).fetch_one(c).await?;
    answer.ok_or(Error::Stale)
}
/// The same outside of a run.
async fn ask(db: &PgPool, account: Uuid, op: &'static str, data: Value) -> Result<Value> {
    call(&mut *db.acquire().await?, account, op, data).await
}
/// What every step of a run tells besides its data: which run it is for.
fn packet(claim: &Value, mut data: Value) -> Value {
    data.as_object_mut()
        .unwrap()
        .extend(claim.as_object().unwrap().clone());
    data
}
/// The last step: `save` or `error` of a run, or `erase` of a connection. The database takes no
/// tokens after it.
async fn end(
    db: &PgPool,
    account: Uuid,
    op: &'static str,
    mut data: Value,
    ended: &Ended,
) -> Result<Value> {
    data["run"] = json!(ended.run());
    ask(db, account, op, data).await
}
struct Run<'a> {
    db: &'a PgPool,
    api: &'a Provider,
    account: Uuid,
    claim: Value,
    access: String,
    /// A new access token whose save has not worked. Nobody else has it.
    unsaved: Option<String>,
    saves: &'a mut Saves,
}
impl Run<'_> {
    async fn step(&self, op: &'static str, data: Value) -> Result<Value> {
        let mut c = self.db.acquire().await?;
        call(&mut c, self.account, op, packet(&self.claim, data)).await
    }
    async fn token(&mut self, rejected: Option<&str>) -> Result<String> {
        // Once more when another process was faster, because its tokens are there then.
        for _ in 0..2 {
            let read = statement(self.account, "read", self.claim.clone());
            let (locked, v) = Locked::read(self.db, read).await?;
            let v = v.ok_or(Error::Stale)?;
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
            // The save could not find what to replace without it.
            let old = text(&v["iv"]).ok_or(Error::Auth)?.to_owned();
            let t = self.api.refresh(&refresh).await?;
            let update = self.api.seal(&t)?;
            let new = text(&update["iv"]).ok_or(Error::Failed)?.to_owned();
            let (db, account) = (self.db.clone(), self.account);
            let update = packet(&self.claim, update);
            let attempt = move |held| {
                let (update, old, new) = (update.clone(), old.clone(), new.clone());
                renew(db.clone(), held, STEP, account, update, old, new)
            };
            let token = text(&t["access_token"]).ok_or(Error::Auth)?.to_owned();
            self.unsaved = Some(token.clone());
            match self.saves.save("WHOOP", Some(locked), attempt).await? {
                Saved::Done => return Ok(token),
                Saved::Newer => self.unsaved = None,
                Saved::Lost => return Err(Error::Failed),
            }
        }
        Err(Error::Failed)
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
                401 if i == 0 => {
                    let rejected = self.access.clone();
                    self.access = self.token(Some(&rejected)).await?
                }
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
    /// Gives what the last step of the run stores.
    async fn sync(&mut self) -> Result<Value> {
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
        Ok(json!({"days":days,"skipped":skipped,"body":measures,"next":w["next"]}))
    }
    /// Asks WHOOP to end the access. `Auth` means that there is nothing to ask it with.
    async fn revoke(&mut self) -> Result<()> {
        let access = match self.token(None).await {
            Ok(access) => access,
            Err(e) => self.unsaved.take().ok_or(e)?,
        };
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            // Somebody who has connected again must not lose the new access.
            self.step("read", json!({})).await?;
            let response = self
                .api
                .client
                .delete(format!("{}/developer/v2/user/access", self.api.base))
                .bearer_auth(&access)
                .timeout(Duration::from_secs(8))
                .send()
                .await;
            if response.is_ok_and(|r| !r.status().is_server_error() && r.status() != 429) {
                return Ok(());
            }
        }
        Err(Error::Failed)
    }
}
/// How often a disconnect asks WHOOP before Kamille forgets the keys anyway. The next poll is the
/// next try, so this takes about an hour.
const TRIES: i64 = 3;
/// Ends the access of a person who has disconnected, and forgets it. Their days and measurements
/// are gone already, and they have their answer.
async fn erase(db: &PgPool, api: &Provider, account: Uuid, claim: &Value) -> Result<()> {
    let mut saves = Saves::of(account);
    let mut job = Run {
        db,
        api,
        account,
        claim: claim.clone(),
        access: String::new(),
        unsaved: None,
        saves: &mut saves,
    };
    let asked = job.revoke().await;
    let ended = saves.close().await;
    match asked {
        Ok(()) | Err(Error::Auth) => {}
        Err(Error::Stale) => return Err(Error::Stale),
        // This can pass, and without the keys nobody could ask again.
        Err(_) => {
            let tries = ask(db, account, "retry", claim.clone()).await?;
            if tries.as_i64().is_some_and(|tries| tries < TRIES) {
                return Ok(());
            }
            tracing::warn!("WHOOP could not be asked to end an access");
        }
    }
    end(db, account, "erase", claim.clone(), &ended).await?;
    Ok(())
}
/// How a sync went, and whether the database knows that.
type Outcome = (Result<()>, Result<()>);
async fn execute(
    db: &PgPool,
    api: &Provider,
    account: Uuid,
    claim: &Value,
    time: Option<Duration>,
) -> Outcome {
    let Ok(run) = serde_json::from_value(claim["run"].clone()) else {
        return (Err(Error::Failed), Err(Error::Failed));
    };
    let mut saves = Saves::of(run);
    let mut job = Run {
        db,
        api,
        account,
        claim: claim.clone(),
        access: String::new(),
        unsaved: None,
        saves: &mut saves,
    };
    let result = match time {
        Some(time) => tokio::time::timeout(time, job.sync())
            .await
            .unwrap_or(Err(Error::Failed)),
        None => job.sync().await,
    };
    let ended = saves.close().await;
    let result = match result {
        Ok(data) => end(db, account, "save", packet(claim, data), &ended).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(_) => (Ok(()), Ok(())),
        Err(e) => (Err(e), fail(db, account, claim, e, &ended).await),
    }
}
/// Records that a run has failed, and tells the person.
async fn fail(db: &PgPool, account: Uuid, claim: &Value, e: Error, ended: &Ended) -> Result<()> {
    let code = match e {
        Error::Auth => "auth",
        Error::Rate => "rate",
        Error::Stale => return Ok(()),
        _ => "failure",
    };
    let data = packet(claim, json!({"code":code}));
    let result = end(db, account, "error", data, ended).await?;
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
        let claim = json!({"mark":mark});
        if mark.is_some() {
            if let Err(e) = erase(db, api, account, &claim).await
                && e != Error::Stale
                && ask(db, account, "retry", claim)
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
            let start = ask(db, account, "start", claim).await;
            match start {
                Err(Error::Stale) => "busy",
                Err(e) => return Err(e),
                Ok(claim) => match execute(db, api, account, &claim, Some(time)).await {
                    (Ok(()), _) => "synced",
                    (Err(e), recorded) => {
                        limited = e == Error::Rate;
                        if !limited
                            && e != Error::Stale
                            && let Ok(id) = serde_json::from_value(claim["run"].clone())
                        {
                            problems.push(id)
                        }
                        if let Err(err) = recorded
                            && err != Error::Stale
                        {
                            return Err(err);
                        }
                        "failed"
                    }
                },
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
    poll_with(db, configured()).await
}
async fn poll_with(
    db: &PgPool,
    api: std::result::Result<Option<Provider>, ()>,
) -> std::result::Result<Value, ()> {
    let Some(api) = api? else {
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
