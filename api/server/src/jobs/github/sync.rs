//! The stored v1 cursor is shared with the old worker so a handoff does
//! not restart a backfill. Only a successful page advances the cursor.
use super::{
    App, connection,
    pages::{Page, Time, bounds, fingerprint, quarter, start, time},
};
use chrono::{Months, TimeDelta, Utc};
use kamille_platform::{
    database::scalar,
    jobs::{
        ends::{Recorded, record},
        tokens::{Saved, Saves},
    },
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::Duration,
};
use uuid::Uuid;

#[derive(Debug, PartialEq)]
pub(super) enum Error {
    Failed,
    Auth,
    Budget,
    Rate(Time),
    Replaced,
    Refused,
}
pub(super) type Result<T> = std::result::Result<T, Error>;
struct Run<'a> {
    db: &'a PgPool,
    app: &'a App,
    run: Uuid,
    credential: Option<Uuid>,
    ticket: Value,
    cursor: Value,
    requests: u32,
    max: u32,
    access: Option<String>,
    pause: Option<Time>,
    added: u64,
    updated: u64,
    skipped: u64,
    saves: &'a mut Saves,
    /// A save needed more than one try. An earlier one could still reach the database.
    late: bool,
}
const STEP: &str = "SELECT public.kamille_worker_github_step($1,$2,$3,$4)";
/// One step of a run. `Replaced` when the run is over or the person has connected again.
async fn step(
    db: &PgPool,
    run: Uuid,
    credential: Option<Uuid>,
    op: &str,
    data: Value,
) -> Result<Value> {
    sqlx::query_scalar::<_, Option<Value>>(STEP)
        .bind(run)
        .bind(credential)
        .bind(op)
        .bind(data)
        .fetch_one(db)
        .await
        .map_err(|_| Error::Failed)?
        .ok_or(Error::Replaced)
}
/// One try to save renewed tokens. The SQL function does not compare them with the old ones.
/// That does no harm: an account has one open run, nothing else renews its tokens, and after an
/// answer that got lost this writes the same ones again. A run renews a second time only if no
/// try of the first save can still come, see `late`.
async fn renew(
    db: PgPool,
    run: Uuid,
    credential: Option<Uuid>,
    tokens: Value,
) -> sqlx::Result<Saved> {
    let saved: Option<Value> = scalar(STEP)
        .bind(run)
        .bind(credential)
        .bind("renew")
        .bind(tokens)
        .fetch_one(&db)
        .await?;
    Ok(saved.map_or(Saved::Lost, |_| Saved::Done))
}
fn fresh(now: Time, viewer: &Value) -> Result<Value> {
    let created = time(&viewer["createdAt"])
        .filter(|t| *t <= now)
        .ok_or(Error::Failed)?;
    let node = viewer["id"]
        .as_str()
        .filter(|n| !n.is_empty())
        .ok_or(Error::Failed)?;
    Ok(
        json!({"v":1,"accountCreatedAt":created,"viewerNodeId":node,"backfillStartedAt":now,
    "nextQuarter":quarter(now),"restricted":{},"recent":{},"lists":{"pullRequests":{},"issues":{},"comments":{}},"privateCommits":{}}),
    )
}
fn resume(cursor: &Value) -> bool {
    cursor["v"] == 1
        && time(&cursor["accountCreatedAt"]).is_some()
        && ["recent", "restricted", "lists", "privateCommits"]
            .iter()
            .all(|key| cursor[key].is_object() || cursor[key].is_null())
        && ["pullRequests", "issues", "comments"]
            .iter()
            .all(|key| cursor["lists"][key].is_object() || cursor["lists"][key].is_null())
}
fn public_done(cursor: &Value) -> bool {
    cursor["nextQuarter"].is_null()
        && ["pullRequests", "issues", "comments"]
            .iter()
            .all(|name| time(&cursor["lists"][name]["doneAt"]).is_some())
}
fn rate(headers: &reqwest::header::HeaderMap, now: Time) -> Time {
    if let Some(secs) = header_number(headers, "retry-after") {
        return now + TimeDelta::seconds(secs.clamp(1, 3600));
    }
    if header_number(headers, "x-ratelimit-remaining") == Some(0)
        && let Some(t) =
            header_number(headers, "x-ratelimit-reset").and_then(|x| Time::from_timestamp(x, 0))
        && t > now
    {
        return t.min(now + TimeDelta::hours(1)) + TimeDelta::seconds(1);
    }
    now + TimeDelta::minutes(1)
}
fn header_number(h: &reqwest::header::HeaderMap, key: &str) -> Option<i64> {
    h.get(key)?.to_str().ok()?.parse().ok()
}

impl Run<'_> {
    async fn save(&mut self, page: Option<Page>) -> Result<()> {
        let mut data = page.map(Page::body).unwrap_or_else(|| json!({}));
        data["cursor"] = self.cursor.clone();
        data["zone"] = self.ticket["zone"].clone();
        let out = step(self.db, self.run, self.credential, "page", data).await?;
        self.added += out["inserted"].as_u64().unwrap_or_default();
        self.updated += out["updated"].as_u64().unwrap_or_default();
        self.skipped += out["skipped"].as_u64().unwrap_or_default();
        Ok(())
    }
    async fn renew(&mut self) -> Result<()> {
        // A try that was given up could write the tokens of then over those of now. The database
        // takes nothing from a run that is over, so the next run can renew them.
        if self.late {
            return Err(Error::Failed);
        }
        let key = &self.app.key;
        let token = key
            .open(
                self.ticket["refresh"].as_str().ok_or(Error::Auth)?,
                self.ticket["nonce"].as_str().ok_or(Error::Auth)?,
            )
            .ok_or(Error::Failed)?;
        let grant = connection::send(
            self.app
                .client
                .post(self.app.token.clone())
                // An answer after the limit loses the new tokens, and the old ones are used up.
                .timeout(Duration::from_secs(15))
                .header("Accept", "application/json")
                .form(&[
                    ("client_id", &self.app.id[..]),
                    ("client_secret", &self.app.secret[..]),
                    ("grant_type", "refresh_token"),
                    ("refresh_token", &token[..]),
                ]),
        )
        .await
        .map_err(|_| Error::Failed)?;
        match grant["error"].as_str() {
            Some("bad_refresh_token" | "invalid_grant" | "expired_token") => {
                return Err(Error::Auth);
            }
            Some(_) => return Err(Error::Failed),
            None => {}
        }
        let access = grant["access_token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(Error::Failed)?;
        let (cipher, iv) = key.seal(access).ok_or(Error::Failed)?;
        let refresh = grant["refresh_token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|v| key.seal(v).ok_or(Error::Failed))
            .transpose()?;
        let data = json!({"access":cipher,"iv":iv,"refresh":refresh.as_ref().map(|x|&x.0),"nonce":refresh.as_ref().map(|x|&x.1),
          "seconds":connection::seconds(&grant["expires_in"]),"refresh_seconds":connection::seconds(&grant["refresh_token_expires_in"]),
          "type":grant["token_type"].as_str().unwrap_or("bearer")});
        let (db, run, credential, tokens) =
            (self.db.clone(), self.run, self.credential, data.clone());
        let tries = Arc::new(AtomicUsize::new(0));
        let count = tries.clone();
        let attempt = move |_| {
            count.fetch_add(1, Relaxed);
            renew(db.clone(), run, credential, tokens.clone())
        };
        let saved = self.saves.save("GitHub", None, attempt).await;
        self.late = tries.load(Relaxed) > 1;
        if saved.map_err(|_| Error::Failed)? != Saved::Done {
            return Err(Error::Failed);
        }
        for field in ["refresh", "nonce"] {
            self.ticket[field] = data[field].clone();
        }
        self.access = Some(access.into());
        Ok(())
    }
    async fn call(&mut self, path: &str, request: Option<Value>) -> Result<Value> {
        if let Some(t) = self.pause {
            return Err(Error::Rate(t));
        }
        if self.requests >= self.max {
            return Err(Error::Budget);
        }
        self.requests += 1;
        let url = self.app.api.join(path).map_err(|_| Error::Failed)?;
        if url.origin() != self.app.api.origin() {
            return Err(Error::Failed);
        }
        if self.access.is_none() {
            if self.ticket["renew"] == true {
                self.renew().await?;
            } else {
                self.access = Some(
                    self.app
                        .key
                        .open(
                            self.ticket["access"].as_str().ok_or(Error::Auth)?,
                            self.ticket["iv"].as_str().ok_or(Error::Auth)?,
                        )
                        .ok_or(Error::Failed)?,
                );
            }
        }
        for attempt in 0..2 {
            let build = match &request {
                Some(q) => self.app.client.post(url.clone()).json(q),
                None => self.app.client.get(url.clone()),
            };
            let mut reply = build
                .bearer_auth(self.access.as_deref().ok_or(Error::Auth)?)
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .timeout(Duration::from_secs(15))
                .send()
                .await
                .map_err(|_| Error::Failed)?;
            let status = reply.status().as_u16();
            if status == 401 {
                if attempt == 1 {
                    return Err(Error::Auth);
                }
                self.renew().await?;
                continue;
            }
            let headers = reply.headers().clone();
            let mut bytes = Vec::new();
            while let Some(chunk) = reply.chunk().await.map_err(|_| Error::Failed)? {
                if bytes.len() + chunk.len() > 12 * 1024 * 1024 {
                    return Err(Error::Failed);
                }
                bytes.extend_from_slice(&chunk);
            }
            let now = Utc::now();
            if status == 429
                || status == 403
                    && (header_number(&headers, "x-ratelimit-remaining") == Some(0)
                        || headers.contains_key("retry-after")
                        || String::from_utf8_lossy(&bytes)
                            .to_ascii_lowercase()
                            .contains("rate limit"))
            {
                return Err(Error::Rate(rate(&headers, now)));
            }
            if matches!(status, 403 | 404) {
                return Err(Error::Refused);
            }
            if status != 200 {
                return Err(Error::Failed);
            }
            let v: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Failed)?;
            let errors = v["errors"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if errors.iter().any(|e| {
                e["type"] == "RATE_LIMITED"
                    || e["message"]
                        .as_str()
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains("secondary rate limit")
            }) {
                return Err(Error::Rate(rate(&headers, now)));
            }
            if !errors.is_empty()
                && errors
                    .iter()
                    .all(|e| matches!(e["type"].as_str(), Some("FORBIDDEN" | "NOT_FOUND")))
            {
                return Err(Error::Refused);
            }
            if !errors.is_empty() {
                return Err(Error::Failed);
            }
            let data = if request.is_some() { &v["data"] } else { &v };
            if !data.is_object() {
                return Err(Error::Failed);
            }
            let remaining = data["rateLimit"]["remaining"]
                .as_i64()
                .or_else(|| header_number(&headers, "x-ratelimit-remaining"));
            if remaining.is_some_and(|n| n < 250)
                && let Some(t) = time(&data["rateLimit"]["resetAt"]).or_else(|| {
                    Time::from_timestamp(header_number(&headers, "x-ratelimit-reset")?, 0)
                })
                && t > now
            {
                self.pause = Some(t.min(now + TimeDelta::hours(1)) + TimeDelta::seconds(1));
            }
            return Ok(data.clone());
        }
        Err(Error::Auth)
    }
    async fn graph(&mut self, query: &str, vars: Value) -> Result<Value> {
        self.call("graphql", Some(json!({"query":query,"variables":vars})))
            .await
    }
    async fn lists(&mut self) -> Result<()> {
        for (name, field, query) in [
            (
                "pullRequests",
                "pullRequests",
                include_str!("pull_requests.graphql"),
            ),
            ("issues", "issues", include_str!("issues.graphql")),
            (
                "comments",
                "issueComments",
                include_str!("comments.graphql"),
            ),
        ] {
            let state = &mut self.cursor["lists"][name];
            if time(&state["startedAt"]).is_none() {
                state["startedAt"] = json!(Utc::now());
                state["after"] = Value::Null;
            }
            let since = time(&state["doneAt"]).map(|t| t - TimeDelta::minutes(10));
            loop {
                let after = self.cursor["lists"][name]["after"].clone();
                let data = self.graph(query, json!({"after":after})).await?;
                let page = Page::list(field, &data)?;
                let done =
                    page.after.is_null() || page.oldest.zip(since).is_some_and(|(a, b)| a < b);
                let state = &mut self.cursor["lists"][name];
                if done {
                    *state = json!({"doneAt":state["startedAt"]});
                } else {
                    if page.after == after {
                        return Err(Error::Failed);
                    }
                    state["after"] = page.after.clone();
                }
                self.save(Some(page)).await?;
                if done {
                    break;
                }
            }
        }
        Ok(())
    }
    async fn quarters(&mut self, floor: Time, recent: bool, now: Time) -> Result<()> {
        if recent && self.cursor["recent"]["quarter"].is_null() {
            let from = time(&self.cursor["recent"]["doneAt"])
                .unwrap_or(now)
                .min(now)
                - TimeDelta::days(14);
            self.cursor["recent"] = json!({"startedAt":now,"quarter":quarter(from.max(floor)),"doneAt":self.cursor["recent"]["doneAt"]});
        }
        loop {
            let (q, after) = if recent {
                (
                    &self.cursor["recent"]["quarter"],
                    &self.cursor["recent"]["after"],
                )
            } else {
                (&self.cursor["nextQuarter"], &self.cursor["reviewsAfter"])
            };
            let Some(q) = q.as_str().map(str::to_owned) else {
                break;
            };
            let after = after.clone();
            let (from, to) = bounds(&q, now)?;
            let data = self
                .graph(
                    include_str!("contributions.graphql"),
                    json!({"from":from,"to":to,"after":after,"commits":after.is_null()}),
                )
                .await?;
            let page = Page::contributions(&data, &q, after.is_null())?;
            if after.is_null() {
                self.cursor["restricted"][&q] = json!(page.restricted);
            }
            if !after.is_null() && after == page.after {
                return Err(Error::Failed);
            }
            if recent {
                let state = &mut self.cursor["recent"];
                state["after"] = page.after.clone();
                if page.after.is_null() {
                    let next = from + Months::new(3);
                    if next > now {
                        *state = json!({"doneAt":state["startedAt"]});
                    } else {
                        state["quarter"] = json!(quarter(next));
                    }
                }
            } else {
                self.cursor["reviewsAfter"] = page.after.clone();
                if page.after.is_null() {
                    if from <= floor {
                        self.cursor["nextQuarter"] = Value::Null;
                        self.cursor["recent"] = json!({"doneAt":self.cursor["backfillStartedAt"].as_str().map(str::to_owned).unwrap_or(now.to_rfc3339())});
                    } else {
                        self.cursor["nextQuarter"] = json!(quarter(from - Months::new(3)));
                    }
                }
            }
            self.save(Some(page)).await?;
        }
        Ok(())
    }
    async fn private(&mut self, floor: Time, now: Time) -> Result<()> {
        let all = self.cursor["privateCommits"]["backfillDoneAt"].is_null();
        let pass = &mut self.cursor["privateCommits"];
        if !all && time(&pass["recentStartedAt"]).is_none() {
            pass["recentStartedAt"] = json!(now);
            pass["repoId"] = Value::Null;
            pass["historyAfter"] = Value::Null;
            pass["cleared"] = json!(false);
        }
        let from = if all {
            floor
        } else {
            let last = time(&pass["recentDoneAt"]).unwrap_or(now).min(now);
            start(&quarter(last - TimeDelta::days(14)))?.max(floor)
        };
        let since = from - TimeDelta::days(14);
        // Persist list positions too. Discovery itself can spend the entire
        // request budget for accounts with many installations or repositories.
        let position = pass["position"].clone();
        let start_page = position["page"].as_u64().unwrap_or(1).clamp(1, 50);
        // Old cursors may lack the viewer node identifier.
        if self.cursor["viewerNodeId"].as_str().is_none() {
            let viewer = self
                .graph(include_str!("viewer.graphql"), json!({}))
                .await?;
            self.cursor["viewerNodeId"] =
                json!(viewer["viewer"]["id"].as_str().ok_or(Error::Failed)?);
        }
        let mut seen = std::collections::HashSet::new();
        for page in start_page..=50 {
            let installations = self
                .call(
                    &format!("user/installations?per_page=100&page={page}"),
                    None,
                )
                .await?;
            let list = installations["installations"]
                .as_array()
                .ok_or(Error::Failed)?;
            let offset = if page == start_page {
                list.iter()
                    .position(|i| i["id"] == position["installation"])
                    .unwrap_or(0)
            } else {
                0
            };
            for installation in &list[offset..] {
                let id = installation["id"].as_u64().ok_or(Error::Failed)?;
                let first = if page == start_page && position["installation"] == id {
                    position["repoPage"].as_u64().unwrap_or(1).clamp(1, 50)
                } else {
                    1
                };
                for n in first..=50 {
                    self.cursor["privateCommits"]["position"] =
                        json!({"page":page,"installation":id,"repoPage":n});
                    self.save(None).await?;
                    let row = self
                        .call(
                            &format!("user/installations/{id}/repositories?per_page=100&page={n}"),
                            None,
                        )
                        .await?;
                    let batch = row["repositories"].as_array().ok_or(Error::Failed)?;
                    let resume = &self.cursor["privateCommits"]["repoId"];
                    let index = batch
                        .iter()
                        .position(|r| r["node_id"] == *resume)
                        .unwrap_or(0);
                    for r in &batch[index..] {
                        if r["private"] != true
                            || r["fork"] == true
                            || r["default_branch"].as_str().is_none()
                        {
                            continue;
                        }
                        let repo = r["node_id"].as_str().ok_or(Error::Failed)?;
                        let name = r["full_name"].as_str().ok_or(Error::Failed)?;
                        if seen.insert(repo.to_owned())
                            && (all || time(&r["pushed_at"]).is_none_or(|t| t >= since))
                        {
                            self.repository(repo, name, from, now, all).await?;
                        }
                    }
                    if batch.len() < 100 {
                        break;
                    }
                }
            }
            if list.len() < 100 {
                break;
            }
            self.cursor["privateCommits"]["position"] = json!({"page":page+1});
            self.save(None).await?;
        }
        self.cursor["privateCommits"]["position"] = Value::Null;
        let pass = &mut self.cursor["privateCommits"];
        if all {
            pass["backfillDoneAt"] = json!(now);
        }
        pass["recentDoneAt"] = json!(time(&pass["recentStartedAt"]).unwrap_or(now));
        pass["recentStartedAt"] = Value::Null;
        pass["cleared"] = json!(false);
        pass["repoId"] = Value::Null;
        pass["historyAfter"] = Value::Null;
        if self.cursor["backfillDoneAt"].is_null() {
            self.cursor["backfillDoneAt"] = json!(now);
        }
        self.save(None).await
    }

    async fn repository(
        &mut self,
        id: &str,
        full: &str,
        from: Time,
        now: Time,
        all: bool,
    ) -> Result<()> {
        let since = from - TimeDelta::days(14);
        let until = now + TimeDelta::days(14);
        let (owner, name) = full.split_once('/').ok_or(Error::Failed)?;
        let pass = &mut self.cursor["privateCommits"];
        if pass["repoId"] != id {
            pass["repoId"] = json!(id);
            pass["historyAfter"] = Value::Null;
            pass["cleared"] = json!(false);
            self.save(None).await?;
        }
        // The first page deletes what is stored, so all pages are saved at once:
        // nobody sees a part of the history, and days that did not change are
        // not counted. The request limit of a run bounds what is held here.
        let mut held: Option<Page> = None;
        let end = loop {
            let pass = &self.cursor["privateCommits"];
            let after = pass["historyAfter"].clone();
            let first = pass["cleared"] != true;
            if !first && after.is_null() {
                break Ok(());
            }
            let vars = json!({"id":self.cursor["viewerNodeId"],"owner":owner,"name":name,"since":since,"until":until,"after":after});
            let data = match self.graph(include_str!("repo_history.graphql"), vars).await {
                Ok(data) => data,
                Err(Error::Refused) => break Ok(()),
                Err(error) => break Err(error),
            };
            let page = match Page::private(&data, id, from, now, all, first) {
                Ok(Some(page)) => page,
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            };
            if !after.is_null() && after == page.after {
                break Err(Error::Failed);
            }
            self.cursor["privateCommits"]["historyAfter"] = page.after.clone();
            self.cursor["privateCommits"]["cleared"] = json!(true);
            match &mut held {
                Some(held) => held.extend(page),
                None => held = Some(page),
            }
        };
        // A run that stops here keeps its pages and its place, or a repository
        // with more pages than a run may ask for would never get done. Until
        // the next run its totals are too low, and the days on the remaining
        // pages are then counted as new.
        if held.is_some() {
            self.save(held).await?;
        }
        end
    }

    async fn run(&mut self) -> Result<()> {
        let now = Utc::now();
        if !resume(&self.cursor) {
            let data = self
                .graph(include_str!("viewer.graphql"), json!({}))
                .await?;
            self.cursor = fresh(now, &data["viewer"])?;
            self.save(None).await?;
        }
        let installations =
            fingerprint(&self.call("user/installations?per_page=100", None).await?)?;
        if self.cursor["restartRequestedAt"].is_string()
            && self.cursor["restartRequestedAt"] != self.cursor["restartHandledAt"]
            || self.cursor["installations"] != installations
                && (!self.cursor["installations"].is_null() || public_done(&self.cursor))
        {
            self.cursor["restartHandledAt"] = self.cursor["restartRequestedAt"].clone();
            self.cursor["backfillStartedAt"] = json!(now);
            self.cursor["backfillDoneAt"] = Value::Null;
            self.cursor["nextQuarter"] = json!(quarter(now));
            self.cursor["recent"] = json!({"doneAt":self.cursor["recent"]["doneAt"]});
            self.cursor["reviewsAfter"] = Value::Null;
            self.cursor["lists"] = json!({});
            self.cursor["privateCommits"] = json!({});
        }
        self.cursor["installations"] = json!(installations);
        self.save(None).await?;
        let floor = start(&quarter(
            time(&self.cursor["accountCreatedAt"]).ok_or(Error::Failed)?,
        ))?;
        if public_done(&self.cursor) {
            self.lists().await?;
            self.quarters(floor, true, now).await?;
        } else {
            self.quarters(floor, false, now).await?;
            self.lists().await?;
        }
        self.private(floor, now).await
    }
}

/// How long one run may take. After it come an open save of tokens and the end of the run, with
/// 66 seconds each. That makes 14:12, and the database gives a run 15 minutes. So there is no
/// room for a third step of that kind. If no try can record the end, the run shows as running
/// until the next start, which for a scheduled sync can take about an hour.
pub(super) const RUN: Duration = Duration::from_secs(12 * 60);
pub(super) async fn execute(
    db: &PgPool,
    q: &bullmq::Queue,
    actor: Option<&str>,
    app: &App,
) -> Result<Option<Value>> {
    let Some((stats, next)) = once(db, actor, app, RUN).await? else {
        return Ok(None);
    };
    if let Some((user, delay)) = next {
        super::submit(q, &user, Some(delay))
            .await
            .map_err(|_| Error::Failed)?;
    }
    Ok(Some(stats))
}
/// One run, and after how many milliseconds the next one of this person goes on.
pub(super) async fn once(
    db: &PgPool,
    actor: Option<&str>,
    app: &App,
    time: Duration,
) -> Result<Option<(Value, Option<(String, u64)>)>> {
    let Some(ticket) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_github_start($1)")
            .bind(actor)
            .fetch_one(db)
            .await
            .map_err(|_| Error::Failed)?
    else {
        return Ok(None);
    };
    let ids = serde_json::from_value(json!([ticket["run"], ticket["credential"]]));
    let (id, credential) = ids.map_err(|_| Error::Failed)?;
    let mut saves = Saves::of(id);
    let mut run = Run {
        db,
        app,
        run: id,
        credential,
        cursor: ticket["cursor"].clone(),
        ticket,
        requests: 0,
        max: if actor.is_some() { 40 } else { 12 },
        access: None,
        pause: None,
        added: 0,
        updated: 0,
        skipped: 0,
        saves: &mut saves,
        late: false,
    };
    let result = tokio::time::timeout(time, run.run())
        .await
        .unwrap_or(Err(Error::Failed));
    let Run {
        ticket,
        requests,
        added,
        updated,
        skipped,
        ..
    } = run;
    let ended = saves.close().await;
    let mut changes = vec![];
    if added + updated > 0 {
        let mut change = json!({"kind":"contribution"});
        if added > 0 {
            change["added"] = json!(added)
        }
        if updated > 0 {
            change["updated"] = json!(updated)
        }
        changes.push(change);
    }
    let mut stats =
        json!({"inserted":added,"updated":updated,"skipped":skipped,"requests":requests});
    let replaced = Ok(Some((json!({"skipped":"replaced"}), None)));
    let (state, retry) = match result {
        Ok(()) => ("ok", None),
        Err(Error::Budget) => ("ok", Some(2000)),
        Err(Error::Rate(t)) => {
            stats["retryAt"] = json!(t);
            (
                "rate",
                Some((t - Utc::now()).num_milliseconds().clamp(2000, 3600000) as u64),
            )
        }
        Err(Error::Auth) => ("auth", None),
        Err(Error::Replaced) => return replaced,
        Err(_) => ("failed", None),
    };
    let report = json!({"stats":stats,"summary":{"v":1,"changes":changes},"changes":added+updated});
    let end = record("GitHub", ended, |run| {
        let answer = step(db, run, credential, state, report.clone());
        async {
            match answer.await {
                Ok(answer) => Ok(Some(answer)),
                Err(Error::Replaced) => Ok(None),
                Err(error) => Err(error),
            }
        }
    })
    .await;
    let answer = match end {
        Recorded::Done(answer) => answer,
        // What follows the end is still to do. Whom to write to is lost with the answer.
        Recorded::Perhaps => Value::Null,
        Recorded::Over => return replaced,
        Recorded::Lost => return Err(Error::Failed),
    };
    if let Some(to) = answer["to"].as_str() {
        let _ = crate::identity::notification_email(
            to,
            "GitHub sync failed",
            "Kamille could not sync GitHub. Check the connection and try again.",
            "View connections",
            &format!("{}/dashboard/integrations", crate::origin::public()),
        )
        .await;
    }
    if matches!(state, "auth" | "failed") {
        return Err(Error::Failed);
    }
    stats["complete"] = json!(retry.is_none());
    let next = match retry {
        Some(delay) => {
            let user = ticket["user"].as_str().ok_or(Error::Failed)?;
            Some((user.to_owned(), delay))
        }
        None => None,
    };
    Ok(Some((stats, next)))
}
