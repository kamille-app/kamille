//! Scheduled and manual Hevy pulls share one account lease. Never send a
//! credential, measurement or workout to Redis.
use super::{
    DateTime, Duration, Failure, Key, Method, PgPool, Utc, Uuid, Value, id, json, request, time,
};
use crate::jobs::{effects, poll_problem};
use kamille_platform::outside;
use serde::Serialize;
mod measurements;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
mod templates;
mod walk;

type Result<T> = std::result::Result<T, Failure>;
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    inserted: u64,
    updated: u64,
    skipped: u64,
    failed: u64,
    pages_fetched: u64,
    pushed: u64,
}
impl Stats {
    fn add(&mut self, action: &str) {
        match action {
            "inserted" => self.inserted += 1,
            "updated" => self.updated += 1,
            "failed" => self.failed += 1,
            _ => self.skipped += 1,
        }
    }
    fn change(&self, kind: &str) -> Value {
        let mut v = json!({"kind":kind});
        for (k, n) in [
            ("added", self.inserted),
            ("updated", self.updated),
            ("failed", self.failed),
            ("sent", self.pushed),
        ] {
            if n > 0 {
                v[k] = json!(n)
            }
        }
        v
    }
}
struct Sync<'a> {
    db: &'a PgPool,
    client: &'a reqwest::Client,
    base: &'a str,
    secret: String,
    account: Uuid,
    grant: Value,
    manual: bool,
}
async fn action(db: &PgPool, ref_id: Uuid, op: &str, args: &Value) -> Result<Value> {
    sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_hevy_sync($1,$2,$3)")
        .bind(ref_id)
        .bind(op)
        .bind(args)
        .fetch_one(db)
        .await
        .map_err(|_| Failure::Database)?
        .ok_or(Failure::Lost)
}
impl Sync<'_> {
    async fn step(&self, op: &str, v: &Value) -> Result<Value> {
        action(self.db,self.account,op,&json!({"credential":self.grant["credential"],"iv":self.grant["iv"],"run":self.grant["run"],"value":v})).await
    }
    async fn send(&self, method: Method, path: &str, payload: Option<&Value>) -> Result<Value> {
        self.step("check", &Value::Null).await?;
        request(self.client, self.base, &self.secret, method, path, payload).await
    }
    async fn page(&self, key: &str, page: u64) -> Result<(Vec<Value>, bool)> {
        let size = if key == "exercise_templates" { 100 } else { 10 };
        if page > 10000 {
            return Err(Failure::Unknown);
        }
        let mut data = self
            .send(
                Method::GET,
                &format!("/v1/{key}?page={page}&pageSize={size}"),
                None,
            )
            .await?;
        let last = data["page_count"].as_u64().ok_or(Failure::Unknown)?;
        if data["page"].as_u64().is_some_and(|n| n != page) {
            return Err(Failure::Unknown);
        }
        let field = if data[key].is_array() { key } else { "data" };
        let Value::Array(items) = data[field].take() else {
            return Err(Failure::Unknown);
        };
        if items.is_empty() && page < last {
            return Err(Failure::Unknown);
        }
        Ok((items, page >= last))
    }
    async fn records(
        &self,
        kind: &str,
        stats: &mut Stats,
        cursor: &mut Value,
        passed: &mut Vec<String>,
    ) -> Result<()> {
        let workouts = kind == "workouts";
        let mut seen = vec![];
        let mut walk = walk::Walk::new(&self.grant["cursor"]["workouts"], Utc::now());
        let mut stop = false;
        loop {
            let (items, last) = self.page(kind, stats.pages_fetched + 1).await?;
            stats.pages_fetched += 1;
            for item in items {
                let k = id(&item["id"]).ok_or(Failure::Unknown)?;
                let result = match self.step(kind, &item).await {
                    Ok(v) => v,
                    Err(Failure::Database) if kind != "routine_folders" => json!("failed"),
                    Err(e) => return Err(e),
                };
                let status = result.as_str().unwrap_or("skipped");
                stats.add(status);
                if kind == "routine_folders" {
                    seen.push(k);
                    continue;
                }
                if workouts {
                    stop |= walk.seen(&k, &item, status);
                    if matches!(status, "export" | "passed") {
                        passed.push(k.clone())
                    }
                }
                if status != "failed" {
                    let what = if workouts { "Workout" } else { "Routine" };
                    cursor[format!("last{what}Id")] = json!(k);
                    cursor[format!("last{what}UpdatedAt")] = item["updated_at"].clone();
                }
            }
            if last || stop || (workouts && walk.resting()) {
                break;
            }
        }
        if workouts {
            let (next, complete) = walk.finish();
            if !complete {
                passed.clear()
            }
            stats.failed = stats
                .failed
                .max(next["failed"].as_array().map_or(0, |a| a.len() as u64));
            cursor["workouts"] = next;
        } else if kind == "routine_folders" {
            self.step("folders_done", &json!(seen)).await?;
        } else {
            cursor["routinesDetail"] = json!("sets-v1");
        }
        Ok(())
    }
    async fn run(&self) -> Result<()> {
        let start = std::time::Instant::now();
        let mut cursor = self.grant["cursor"].clone();
        if !cursor.is_object() {
            cursor = json!({});
        }
        let mut passed = vec![];
        let mut workouts = Stats::default();
        self.records("workouts", &mut workouts, &mut cursor, &mut passed)
            .await?;
        let mut stats = json!({"workouts":workouts});
        let mut changes = vec![workouts.change("workout")];
        let mut total = workouts;
        let mut failures = vec![];
        for (name, kind, field) in [
            ("routines", "routine", "routines"),
            ("body_measurements", "measurement", "measurements"),
            ("routine_folders", "routine_folder", "routineFolders"),
            ("exercise_templates", "exercise", "exerciseTemplates"),
        ] {
            let mut part = Stats::default();
            let result = match name {
                "body_measurements" => self.measurements(&mut part).await,
                "exercise_templates" => self.templates(&mut part, &mut cursor).await,
                _ => {
                    self.records(name, &mut part, &mut cursor, &mut passed)
                        .await
                }
            };
            let mut change = part.change(kind);
            if let Err(e) = result {
                if matches!(e, Failure::Lost) {
                    return Err(e);
                }
                if name == "exercise_templates" {
                    cursor["exerciseTemplatesFailed"] = json!(true)
                }
                if matches!(e, Failure::Refused(401..=404)) {
                    change["unavailable"] = json!(1)
                } else {
                    failures.push(kind)
                }
            }
            changes.push(change);
            stats[field] = json!(part);
            total.pages_fetched += part.pages_fetched;
            total.failed += part.failed;
            if matches!(name, "routines" | "body_measurements") {
                total.inserted += part.inserted;
                total.updated += part.updated;
                total.skipped += part.skipped;
                total.pushed += part.pushed;
            }
        }
        changes.retain(|c| c.as_object().is_some_and(|o| o.len() > 1));
        stats["total"] = json!({"inserted":total.inserted,"updated":total.updated,"skipped":total.skipped,"pagesFetched":total.pages_fetched,"duration_ms":start.elapsed().as_millis()});
        let mut summary = json!({"v":1,"changes":changes});
        if !failures.is_empty() {
            summary["incomplete"] = json!(failures)
        }
        self.step("finish",&json!({"cursor":cursor,"passed":passed,"stats":stats,"summary":summary,"failed":total.failed+failures.len() as u64,
 "changed":total.inserted+total.updated+total.pushed})).await?;
        Ok(())
    }
}
async fn sync(db: &PgPool, grant: Value, manual: bool) -> Result<()> {
    let account =
        serde_json::from_value(grant["account"].clone()).map_err(|_| Failure::Database)?;
    let secret =
        Key::load().and_then(|key| key.open(grant["access"].as_str()?, grant["iv"].as_str()?));
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| Failure::Unknown)?;
    let job = Sync {
        db,
        client: &client,
        base: outside::service("https://api.hevyapp.com"),
        secret: secret.unwrap_or_default(),
        account,
        grant,
        manual,
    };
    let result = if job.secret.is_empty() {
        Err(Failure::Unknown)
    } else {
        job.run().await
    };
    if let Err(e) = result {
        if !matches!(e, Failure::Lost)
            && let Ok(out) = job
                .step(
                    "error",
                    &json!({"limited":matches!(e,Failure::Refused(429))}),
                )
                .await
            && let Some(to) = out["to"].as_str()
        {
            let _ = crate::identity::notification_email(
                to,
                "Hevy sync failed",
                "Kamille could not sync Hevy. Check the connection and try again.",
                "View connections",
                &format!("{}/dashboard/integrations", crate::origin::public()),
            )
            .await;
        }
        return Err(e);
    }
    if let (Some(actor), Ok(url)) = (job.grant["user"].as_str(), std::env::var("REDIS_URL")) {
        let _ = effects::hevy_drain(actor, &url).await;
    }
    Ok(())
}
pub(in crate::jobs) async fn poll(db: &PgPool) -> std::result::Result<Value, ()> {
    let accounts: Vec<Uuid> =
        sqlx::query_scalar("SELECT * FROM public.kamille_worker_hevy_targets()")
            .fetch_all(db)
            .await
            .map_err(|_| ())?;
    let mut counts = json!({"checked":accounts.len(),"synced":0,"busy":0,"failed":0,"deferred":0});
    let mut problems = vec![];
    for account in accounts {
        let k = match action(db, account, "start", &json!({})).await {
            Err(Failure::Lost) => "busy",
            Err(_) => return Err(()),
            Ok(grant) => {
                let run = serde_json::from_value(grant["run"].clone()).map_err(|_| ())?;
                match sync(db, grant, false).await {
                    Ok(()) => "synced",
                    Err(Failure::Lost) => "busy",
                    Err(_) => {
                        problems.push(run);
                        "failed"
                    }
                }
            }
        };
        counts[k] = json!(counts[k].as_u64().unwrap() + 1);
    }
    poll_problem(db, "hevy", problems).await?;
    Ok(counts)
}
pub(in crate::jobs) async fn drain(db: &PgPool) -> std::result::Result<bool, ()> {
    let Some(ticket) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_hevy_request()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(false);
    };
    if ticket["grant"].is_object() {
        let _ = sync(db, ticket["grant"].clone(), true).await;
    }
    Ok(true)
}
