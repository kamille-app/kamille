//! Spotify access is scoped to the current link ticket or the exact sync
//! run. Keep provider bodies and identifying URLs out of errors and logs.
use kamille_platform::{integration_key::Key, settings};
use reqwest::{Client, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

/// The server's rehearsal of every job sets where its stand-in has an address.
#[cfg(feature = "queue-rehearsal")]
pub static REHEARSAL: std::sync::OnceLock<fn(&'static str) -> &'static str> =
    std::sync::OnceLock::new();
/// The address of an outside service. Only a rehearsal has another one.
fn service(address: &'static str) -> &'static str {
    #[cfg(feature = "queue-rehearsal")]
    if let Some(stand_in) = REHEARSAL.get() {
        return stand_in(address);
    }
    address
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Error {
    Unavailable,
    Grant,
    Denied(u16),
    Rate(i64),
    Stopped,
    Missing,
}
type Result<T> = std::result::Result<T, Error>;
impl From<reqwest::Error> for Error {
    fn from(_: reqwest::Error) -> Self {
        Self::Unavailable
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}
fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
struct Provider {
    client: Client,
    key: Key,
    id: String,
    secret: String,
    token_url: String,
    base: String,
}
async fn read(mut r: Response, refresh: bool) -> Result<Value> {
    let status = r.status().as_u16();
    if status == 429 {
        let wait = r
            .headers()
            .get("retry-after")
            .and_then(|s| s.to_str().ok()?.parse::<i64>().ok())
            .filter(|v| *v > 0 && *v <= i32::MAX as i64)
            .unwrap_or(60);
        return Err(Error::Rate(wait));
    }
    if status == 404 {
        return Err(Error::Missing);
    }
    let mut bytes = vec![];
    while let Some(chunk) = r.chunk().await? {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return Err(Error::Unavailable);
        }
        bytes.extend_from_slice(&chunk);
    }
    let data = serde_json::from_slice::<Value>(&bytes).ok();
    match status {
        200..=299 => data.ok_or(Error::Unavailable),
        400..=499 if refresh && data.is_some_and(|v| v["error"] == "invalid_grant") => {
            Err(Error::Grant)
        }
        401 | 403 => Err(Error::Denied(status)),
        _ => Err(Error::Unavailable),
    }
}
impl Provider {
    fn configured() -> Result<Option<Self>> {
        let Some((id, secret)) = settings::credentials("spotify") else {
            return Ok(None);
        };
        Ok(Some(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .build()?,
            key: Key::load().ok_or(Error::Unavailable)?,
            id,
            secret,
            token_url: service("https://accounts.spotify.com/api/token").into(),
            base: service("https://api.spotify.com/v1").into(),
        }))
    }
    async fn grant(&self, code: &str, refresh: bool) -> Result<Value> {
        let redirect = kamille_platform::origin::callback("spotify");
        let form = if refresh {
            vec![("grant_type", "refresh_token"), ("refresh_token", code)]
        } else {
            vec![
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", redirect.as_str()),
            ]
        };
        let response = self
            .client
            .post(&self.token_url)
            .basic_auth(&self.id, Some(&self.secret))
            .form(&form)
            .send()
            .await?;
        read(response, refresh).await
    }
    async fn get(&self, access: &str, path: &str) -> Result<Value> {
        read(
            self.client
                .get(format!("{}/{path}", self.base))
                .bearer_auth(access)
                .send()
                .await?,
            false,
        )
        .await
    }
    fn encrypt(&self, v: &Value, previous: Option<&str>) -> Result<Value> {
        let (access, iv) = self
            .key
            .seal(text(&v["access_token"]).ok_or(Error::Unavailable)?)
            .ok_or(Error::Unavailable)?;
        let (refresh, nonce) = self
            .key
            .seal(
                text(&v["refresh_token"])
                    .or(previous)
                    .ok_or(Error::Unavailable)?,
            )
            .ok_or(Error::Unavailable)?;
        let seconds = v["expires_in"]
            .as_i64()
            .filter(|n| (1..=i32::MAX as i64).contains(n))
            .ok_or(Error::Unavailable)?;
        Ok(json!({"access":access,"iv":iv,"refresh":refresh,"nonce":nonce,"seconds":seconds}))
    }
    fn code(&self, t: &Value) -> Option<String> {
        let plain = self.key.open(text(&t["cipher"])?, text(&t["nonce"])?)?;
        let v: Value = serde_json::from_str(&plain).ok()?;
        if v["id"] != t["id"]
            || v["user"] != t["user"]
            || v["provider"] != "spotify"
            || v["operation"] != "link"
            || t["operation"] != "link"
        {
            return None;
        }
        text(&v["data"]["code"])
            .filter(|s| s.encode_utf16().count() <= 2048 && !s.chars().any(char::is_control))
            .map(str::to_owned)
    }
    async fn link(&self, t: &Value) -> Result<Value> {
        let code = self.code(t).ok_or(Error::Unavailable)?;
        let tokens = self.grant(&code, false).await?;
        let mut d = self.encrypt(&tokens, None)?;
        let profile = self
            .get(
                text(&tokens["access_token"]).ok_or(Error::Unavailable)?,
                "me",
            )
            .await?;
        d["profile"] = json!(
            text(&profile["account_id"])
                .or_else(|| text(&profile["id"]))
                .ok_or(Error::Unavailable)?
        );
        d["scope"]=json!(tokens["scope"].as_str().unwrap_or("user-read-recently-played user-top-read playlist-read-private playlist-read-collaborative user-library-read"));
        Ok(d)
    }
}
async fn claim(db: &PgPool) -> Result<bool> {
    let Some(t) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_spotify_claim_link()")
            .fetch_one(db)
            .await?
    else {
        return Ok(false);
    };
    let ticket: Uuid = serde_json::from_value(t["id"].clone()).map_err(|_| Error::Unavailable)?;
    let d = if let Some(api) = Provider::configured()? {
        match api.link(&t).await {
            Ok(v) => v,
            Err(e) => json!({"denied":e==Error::Denied(403)}),
        }
    } else {
        json!({})
    };
    sqlx::query("SELECT public.kamille_worker_spotify_link($1,$2)")
        .bind(ticket)
        .bind(d)
        .execute(db)
        .await?;
    Ok(true)
}
#[expect(
    clippy::result_unit_err,
    reason = "callers only need to know that it failed"
)]
pub async fn drain_link(db: &PgPool) -> std::result::Result<bool, ()> {
    claim(db).await.map_err(|_| ())
}

mod catalog;
mod playlists;
use chrono::Utc;
use std::collections::BTreeSet;

async fn call(db: &PgPool, account: Uuid, action: &str, d: Value) -> Result<Option<Value>> {
    Ok(
        sqlx::query_scalar("SELECT public.kamille_worker_spotify($1,$2,$3)")
            .bind(account)
            .bind(action)
            .bind(d)
            .fetch_one(db)
            .await?,
    )
}
struct Run<'a> {
    api: &'a Provider,
    db: &'a PgPool,
    account: Uuid,
    grant: Value,
    manual: bool,
    days: i32,
    deadline: Option<tokio::time::Instant>,
    pause: Option<tokio::time::Instant>,
    access: Option<String>,
    cursor: Value,
    changes: Vec<Value>,
    skipped: u64,
    failed: BTreeSet<String>,
    wait: BTreeSet<String>,
    incomplete: BTreeSet<String>,
    retry: i64,
}
impl Run<'_> {
    async fn step(&self, op: &str, mut data: Value) -> Result<Value> {
        data["run"] = self.grant["run"].clone();
        data["credential"] = self.grant["credential"].clone();
        data["days"] = json!(self.days);
        call(self.db, self.account, op, data)
            .await?
            .ok_or(Error::Unavailable)
    }
    async fn token(&self, force: bool) -> Result<String> {
        let v = self.step("read", json!({})).await?;
        if self.grant["credential"].is_null() {
            return Err(Error::Grant);
        }
        let open = |key: &str, iv: &str| self.api.key.open(text(&v[key])?, text(&v[iv])?);
        if !force && v["fresh"] == true {
            return open("access", "iv").ok_or(Error::Unavailable);
        }
        let token = open("refresh", "nonce").ok_or(Error::Unavailable)?;
        let new = self.api.grant(&token, true).await?;
        let mut d = self.api.encrypt(&new, Some(&token))?;
        d["old"] = v["iv"].clone();
        self.step("renew", d).await?;
        Ok(text(&new["access_token"])
            .ok_or(Error::Unavailable)?
            .to_owned())
    }
    async fn get(&mut self, path: &str) -> Result<Value> {
        if let Some(deadline) = self.deadline {
            if let Some(until) = self.pause {
                tokio::time::sleep_until(until).await
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(Error::Stopped);
            }
        }
        let result = self.fetch(path).await;
        if self.deadline.is_some() && !self.manual {
            self.pause = Some(tokio::time::Instant::now() + Duration::from_millis(400))
        }
        result
    }
    async fn fetch(&mut self, path: &str) -> Result<Value> {
        if self.access.is_none() {
            self.access = Some(self.token(false).await?)
        }
        let v = self.api.get(self.access.as_deref().unwrap(), path).await;
        if v == Err(Error::Denied(401)) {
            let fresh = self.token(true).await?;
            self.access = Some(fresh.clone());
            self.api.get(&fresh, path).await
        } else {
            v
        }
    }
    fn full(&self) -> bool {
        self.manual || self.grant["full"] == true
    }
    async fn sync(&mut self) -> Result<()> {
        if self.manual {
            super::prune(self.db, "spotify", i64::MAX, 1).await?;
        }
        self.plays().await?;
        let playlists = if self.full() {
            Some(self.lists().await?)
        } else {
            None
        };
        self.refill().await?;
        self.deadline = Some(
            tokio::time::Instant::now() + Duration::from_secs(if self.manual { 15 } else { 75 }),
        );
        match self.playlists(playlists).await {
            Err(Error::Stopped) => Ok(()),
            x => x,
        }
    }
    async fn finish(&mut self, out: Result<()>) -> Result<()> {
        let code = match out {
            Err(Error::Grant) => "grant",
            Err(Error::Denied(_)) => "denied",
            Err(Error::Rate(t)) => {
                self.cursor["retryAt"] = json!(now() + 1000 * t);
                "rate"
            }
            Err(_) => "error",
            Ok(()) => "ok",
        };
        let mut updated = 0;
        let mut inserted = 0;
        let mut changed = 0;
        if !self.failed.is_empty() {
            if let Some(v) = self.changes.iter_mut().find(|v| v["kind"] == "playlist") {
                v["failed"] = json!(self.failed.len())
            } else {
                self.changes
                    .push(json!({"kind":"playlist","failed":self.failed.len()}))
            }
        }
        for change in &self.changes {
            let count = ["added", "removed", "updated"]
                .iter()
                .filter_map(|k| change[k].as_u64())
                .sum::<u64>();
            changed += count;
            if change["kind"] == "play" {
                inserted = count
            } else if change["kind"] != "playlist_song" {
                updated += count
            }
        }
        self.changes.retain_mut(|v| {
            let obj = v.as_object_mut().unwrap();
            obj.retain(|_, v| v != 0);
            obj.len() > 1
        });
        let mut summary = json!({"v":1,"changes":self.changes});
        if !self.wait.is_empty() {
            summary["waiting"] = json!(self.wait);
            self.cursor["waiting"] = json!({"what":"Spotify playlist updates","at":self.retry})
        }
        if !self.incomplete.is_empty() {
            summary["incomplete"] = json!(self.incomplete)
        }
        let failed = self.failed.len() + self.incomplete.len();
        self.step(if out.is_err(){"error"}else{"finish"},json!({"code":code,"cursor":self.cursor,"full":self.full(),
 "stats":{"inserted":inserted,"updated":updated,"skipped":self.skipped},"summary":summary,"changed":changed,"failed":failed})).await?;
        out
    }
}
fn now() -> i64 {
    Utc::now().timestamp_millis()
}
async fn execute(
    api: &Provider,
    db: &PgPool,
    account: Uuid,
    grant: Value,
    manual: bool,
) -> Result<()> {
    let mut cursor = grant["cursor"].clone();
    if !cursor.is_object() {
        cursor = json!({})
    }
    if let Some(items) = cursor["unavailable"].as_array_mut() {
        items.retain(|t| {
            t["checkedAt"]
                .as_i64()
                .is_some_and(|x| x > now() - 86_400_000)
        })
    }
    let days = settings::spotify_retention_days();
    let mut run = Run {
        api,
        db,
        account,
        grant,
        manual,
        days: days.unwrap_or(30),
        deadline: None,
        pause: None,
        access: None,
        cursor,
        changes: vec![],
        skipped: 0,
        failed: BTreeSet::new(),
        wait: BTreeSet::new(),
        incomplete: BTreeSet::new(),
        retry: i64::MAX,
    };
    let out = if days.is_err() {
        Err(Error::Unavailable)
    } else {
        run.sync().await
    };
    run.finish(out).await
}
async fn run(db: &PgPool, api: &Provider) -> Result<Value> {
    super::prune(db, "spotify", i64::MAX, 1).await?;
    let targets: Vec<Uuid> = sqlx::query_scalar("SELECT public.kamille_worker_spotify_targets()")
        .fetch_all(db)
        .await?;
    let mut problems = vec![];
    let mut failed = 0;
    for &account in &targets {
        let Some(g) = call(db, account, "start", json!({})).await? else {
            continue;
        };
        let id = serde_json::from_value(g["run"].clone()).map_err(|_| Error::Unavailable)?;
        if execute(api, db, account, g, false).await.is_err() {
            problems.push(id);
            failed += 1
        }
    }
    super::poll_problem(db, "spotify", problems)
        .await
        .map_err(|_| Error::Unavailable)?;
    Ok(json!({"checked":targets.len(),"failed":failed}))
}
#[expect(
    clippy::result_unit_err,
    reason = "callers only need to know that it failed"
)]
pub async fn poll(db: &PgPool) -> std::result::Result<Value, ()> {
    let Some(api) = Provider::configured().map_err(|_| ())? else {
        return Ok(json!({"checked":0,"failed":0}));
    };
    run(db, &api).await.map_err(|_| ())
}
#[expect(
    clippy::result_unit_err,
    reason = "callers only need to know that it failed"
)]
pub async fn drain(db: &PgPool) -> std::result::Result<bool, ()> {
    if settings::credentials("spotify").is_none() {
        return Ok(false);
    }
    let Some(t) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_spotify_request()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(false);
    };
    if let Some(g) = t.get("grant") {
        let api = Provider::configured().map_err(|_| ())?.ok_or(())?;
        let _ = execute(
            &api,
            db,
            serde_json::from_value(t["account"].clone()).map_err(|_| ())?,
            g.clone(),
            true,
        )
        .await;
    }
    Ok(true)
}
fn insights() -> bool {
    std::env::var("SPOTIFY_INSIGHTS").as_deref() != Ok("off")
}
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
