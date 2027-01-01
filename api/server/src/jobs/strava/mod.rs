//! One app-wide budget for manual and scheduled sync. Never log a provider
//! response, an authorization code, or a URL carrying a photo signature.
pub(super) mod connection;
mod detail;
mod quota;
mod reports;
mod sync;
use chrono::{DateTime, Utc};
use kamille_platform::files::Covers;
fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
use crate::{identity::notification_email, integration_key::Key};
use kamille_platform::settings;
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
    Refused,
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
async fn call(c: &mut PgConnection, account: Uuid, op: &str, data: Value) -> Result<Value> {
    sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_strava($1,$2,$3)")
        .bind(account)
        .bind(op)
        .bind(data)
        .fetch_one(c)
        .await?
        .ok_or(Error::Stale)
}
struct Run<'a, S: Covers> {
    db: &'a PgPool,
    api: &'a Provider,
    account: Uuid,
    claim: Value,
    store: &'a S,
    requests: i64,
    failures: u8,
    access: String,
}
impl<S: Covers> Run<'_, S> {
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
    async fn get(&mut self, path: &str) -> Result<Value> {
        for attempt in 0..2 {
            self.requests += 1;
            quota::count();
            self.failures = self.failures.saturating_add(1);
            let r = self
                .api
                .client
                .get(format!("{}/api/v3/{path}", self.api.base))
                .bearer_auth(&self.access)
                .send()
                .await?;
            quota::sample(r.headers());
            match r.status().as_u16() {
                200..=299 => {
                    let v = read(r).await?;
                    self.failures = 0;
                    return Ok(v);
                }
                401 if attempt == 0 => {
                    self.access = self.token(Some(&self.access)).await?;
                }
                429 => return Err(Error::Rate),
                403 | 404 => {
                    self.failures = 0;
                    return Err(Error::Refused);
                }
                _ => return Err(Error::Failed),
            }
        }
        Err(Error::Failed)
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
                "Strava sync failed",
                "Kamille could not sync Strava. Check the connection and try again.",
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
fn configured() -> std::result::Result<Option<Provider>, ()> {
    let Some((id, secret)) = settings::credentials("strava") else {
        return Ok(None);
    };
    let api = Provider {
        client: Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| ())?,
        base: kamille_platform::outside::service("https://www.strava.com").into(),
        id,
        secret,
        key: Key::load().ok_or(())?,
    };
    Ok(Some(api))
}
impl Provider {
    async fn refresh(&self, refresh: &str) -> Result<Value> {
        let response = self
            .client
            .post(format!("{}/oauth/token", self.base))
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh),
                ("client_id", &self.id),
                ("client_secret", &self.secret),
            ])
            .send()
            .await?;
        match response.status().as_u16() {
            200..=299 => read(response).await,
            429 => Err(Error::Rate),
            400 | 401 => Err(if grant_lost(&read(response).await?) {
                Error::Auth
            } else {
                Error::Failed
            }),
            _ => Err(Error::Failed),
        }
    }
    fn seal(&self, t: &Value) -> Result<Value> {
        let (access, iv) = self
            .key
            .seal(text(&t["access_token"]).ok_or(Error::Failed)?)
            .ok_or(Error::Failed)?;
        let (refresh, nonce) = self
            .key
            .seal(text(&t["refresh_token"]).ok_or(Error::Failed)?)
            .ok_or(Error::Failed)?;
        let seconds = t["expires_at"]
            .as_i64()
            .and_then(|v| v.checked_sub(Utc::now().timestamp()))
            .or_else(|| t["expires_in"].as_i64())
            .filter(|v| (1..=86400).contains(v))
            .ok_or(Error::Failed)?;
        Ok(
            json!({"access":access,"iv":iv,"refresh":refresh,"nonce":nonce,"seconds":seconds,"type":text(&t["token_type"]).unwrap_or("Bearer")}),
        )
    }
}
fn grant_lost(body: &Value) -> bool {
    let Some(errors) = body["errors"].as_array() else {
        return false;
    };
    let mut lost = false;
    for e in errors {
        let lower = |k: &str| text(&e[k]).unwrap_or_default().to_ascii_lowercase();
        let res = lower("resource");
        let field = lower("field");
        if matches!(res.as_str(), "application" | "client")
            || matches!(field.as_str(), "client_id" | "client_secret")
        {
            return false;
        }
        lost |= lower("code") == "invalid" && (res == "refreshtoken" || field == "refresh_token");
    }
    lost
}
/// How long one run may take.
const RUN: Duration = Duration::from_secs(720);
async fn execute(
    db: &PgPool,
    store: &impl Covers,
    api: &Provider,
    account: Uuid,
    mut claim: Value,
    left: &mut i64,
    time: Duration,
) -> Result<()> {
    let mut job = Run {
        db,
        store,
        api,
        account,
        claim: json!({"credential":claim["credential"],"run":claim["run"]}),
        requests: 0,
        failures: 0,
        access: String::new(),
    };
    let result = tokio::time::timeout(time, job.sync(claim["cursor"].take(), left))
        .await
        .unwrap_or(Err(Error::Failed));
    if let Err(e) = result {
        job.fail(e).await?;
        if e == Error::Rate {
            note_wait(db, account).await?;
        }
    }
    result
}
async fn note_wait(db: &PgPool, account: Uuid) -> Result<()> {
    let note = json!({"continuesAt":quota::next(100),"usage":quota::usage()});
    sqlx::query("SELECT public.kamille_worker_strava($1,'wait',$2)")
        .bind(account)
        .bind(note)
        .execute(db)
        .await?;
    Ok(())
}
async fn run(db: &PgPool, store: &impl Covers, api: &Provider, time: Duration) -> Result<Value> {
    reports::check(db, api).await?;
    let mut summary = counts();
    let accounts: Vec<Uuid> =
        sqlx::query_scalar("SELECT * FROM public.kamille_worker_strava_targets()")
            .fetch_all(db)
            .await?;
    let mut remaining = accounts.len() as i64;
    let mut left = 50i64;
    let mut limited = false;
    let mut problems = vec![];
    for account in accounts {
        let mut share = (left.max(0) + remaining - 1) / remaining;
        remaining -= 1;
        let allowance = share;
        let k = if limited {
            note_wait(db, account).await?;
            "deferred"
        } else {
            let claim = sqlx::query_scalar::<_, Option<Value>>(
                "SELECT public.kamille_worker_strava($1,'start','{}')",
            )
            .bind(account)
            .fetch_one(db)
            .await?;
            if let Some(ticket) = claim {
                let id =
                    serde_json::from_value(ticket["run"].clone()).map_err(|_| Error::Failed)?;
                match execute(db, store, api, account, ticket, &mut share, time).await {
                    Ok(()) => "synced",
                    Err(Error::Stale) => "busy",
                    Err(Error::Rate) => {
                        limited = true;
                        "failed"
                    }
                    Err(_) => {
                        problems.push(id);
                        "failed"
                    }
                }
            } else {
                "busy"
            }
        };
        left -= allowance - share;
        for name in [k, "checked"] {
            summary[name] = json!(summary[name].as_u64().unwrap() + 1);
        }
    }
    super::poll_problem(db, "strava", problems)
        .await
        .map_err(|_| Error::Failed)?;
    Ok(summary)
}
pub(super) async fn poll(db: &PgPool, store: &impl Covers) -> std::result::Result<Value, ()> {
    let Some(api) = configured()? else {
        return Ok(counts());
    };
    run(db, store, &api, RUN).await.map_err(|_| ())
}
pub(super) async fn drain(db: &PgPool, store: &impl Covers) -> std::result::Result<bool, ()> {
    let Some(api) = configured()? else {
        return Ok(false);
    };
    let Some(ticket) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_strava_request()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(false);
    };
    if let Some(grant) = ticket.get("grant") {
        let account = serde_json::from_value(ticket["account"].clone()).map_err(|_| ())?;
        let _ = execute(db, store, &api, account, grant.clone(), &mut 50, RUN).await;
    }
    Ok(true)
}
#[test]
fn invalid_application_does_not_revoke_the_athlete() {
    let mut v = json!({"errors":[{"resource":"RefreshToken","code":"invalid"}]});
    assert!(grant_lost(&v));
    v["errors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"field":"client_secret","code":"invalid"}));
    assert!(!grant_lost(&v));
}
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod tokens;
async fn refresh_one(
    db: &PgPool,
    store: &impl Covers,
    api: &Provider,
    claim: &Value,
) -> Result<Value> {
    let account = serde_json::from_value(claim["account"].clone()).map_err(|_| Error::Failed)?;
    let id = text(&claim["id"]).ok_or(Error::Failed)?;
    let mut job = Run {
        db,
        store,
        api,
        account,
        claim: claim.clone(),
        requests: 0,
        failures: 0,
        access: String::new(),
    };
    let known = job.step("known", json!({})).await?;
    job.access = job.token(None).await?;
    job.step("note", json!({})).await?;
    let (complete, imported, failed) = job.detail(id, &known, true).await?;
    if complete {
        job.step("note", json!({"complete":true})).await?;
    }
    Ok(json!({"done":true,"imported":imported,"failed":failed}))
}
const REFRESH: &str = "SELECT public.kamille_worker_strava_refresh($1)";
pub(super) async fn refresh(db: &PgPool, store: &impl Covers) -> std::result::Result<bool, ()> {
    let Some(claim) = claim_refresh(db).await? else {
        return Ok(false);
    };
    if claim.get("lease").is_none() {
        return Ok(true);
    }
    let api = configured()?;
    refresh_claimed(db, store, api.as_ref(), claim, Duration::from_secs(27)).await?;
    Ok(true)
}
async fn claim_refresh(db: &PgPool) -> std::result::Result<Option<Value>, ()> {
    let claim = sqlx::query_scalar(REFRESH).bind(json!({}));
    claim.fetch_one(db).await.map_err(|_| ())
}
/// Reads the workout anew in this time, and records how that went.
async fn refresh_claimed(
    db: &PgPool,
    store: &impl Covers,
    api: Option<&Provider>,
    mut claim: Value,
    time: Duration,
) -> std::result::Result<(), ()> {
    if let Some(api) = api
        && let Ok(Ok(result)) =
            tokio::time::timeout(time, refresh_one(db, store, api, &claim)).await
    {
        claim
            .as_object_mut()
            .unwrap()
            .extend(result.as_object().unwrap().clone());
    }
    let end = sqlx::query(REFRESH).bind(claim).execute(db).await;
    end.map(|_| ()).map_err(|_| ())
}
