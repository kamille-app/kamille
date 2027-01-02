pub(super) mod connection;
mod old;
mod pull;
mod push;
const KINDS: [&str; 5] = ["project", "label", "filter", "section", "task"];
mod state;
mod transport;
use kamille_platform::settings;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn remote_id(v: &Value) -> Option<String> {
    text(v)
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}
struct Run<'a> {
    db: &'a PgPool,
    writer: Option<PgPool>,
    user: &'a str,
    grant: Value,
    http: transport::Transport,
    cursor: Value,
    /// Added, updated, removed, sent and not sent, for each kind.
    counts: [[u64; 5]; 5],
    failed: u64,
}
impl Run<'_> {
    async fn step(&self, c: &mut PgConnection, op: &str, mut d: Value) -> Result<Value, ()> {
        for key in ["run", "credential", "profile"] {
            d[key] = self.grant[key].clone()
        }
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_todoist($1,$2,$3)")
            .bind(self.user)
            .bind(op)
            .bind(d)
            .fetch_one(c)
            .await
            .map_err(|_| ())?
            .ok_or(())
    }
}
mod extras;
use bullmq::{Job, Queue, options::DeduplicationOptions, types::RemoveOnFinish};
use std::time::Duration;

pub(super) fn enabled() -> bool {
    std::env::var("KAMILLE_RUST_TODOIST").as_deref() == Ok("1")
}
async fn start(db: &PgPool, user: &str, trigger: &str) -> Result<Option<Value>, ()> {
    sqlx::query_scalar("SELECT public.kamille_worker_todoist($1,'start',$2)")
        .bind(user)
        .bind(json!({"trigger":trigger}))
        .fetch_one(db)
        .await
        .map_err(|_| ())
}
impl<'a> Run<'a> {
    fn new(db: &'a PgPool, user: &'a str, grant: Value) -> Result<Self, ()> {
        let cursor = if grant["cursor"].is_object() {
            grant["cursor"].clone()
        } else {
            json!({})
        };
        Ok(Self {
            db,
            writer: crate::todoist_refresh::writer(),
            user,
            grant,
            cursor,
            counts: [[0; 5]; 5],
            failed: 0,
            http: transport::Transport::new()?,
        })
    }
    async fn sync(&mut self, trigger: &str) -> Result<(), ()> {
        self.flush().await?;
        self.pull().await?;
        self.push(trigger == "manual").await?;
        self.send_views().await?;
        if trigger == "scheduled" && self.grant["karmaDue"] == true && self.karma().await.is_err() {
            tracing::warn!("Todoist productivity refresh unavailable")
        }
        Ok(())
    }
    async fn execute(&mut self, trigger: &str) -> Result<Value, ()> {
        let done = self.sync(trigger).await;
        let count = self.counts.iter().flat_map(|row| &row[..4]).sum::<u64>();
        let pushed = self.counts.iter().map(|row| row[3]).sum::<u64>();
        let mut changes = KINDS
            .iter()
            .enumerate()
            .filter(|(_, k)| **k != "filter")
            .map(|(i, k)| {
                let [added, updated, removed, sent, unsent] = self.counts[i];
                json!({"kind":k,"added":added,"updated":updated,"removed":removed,"sent":sent,"sendFailed":unsent})
            })
            .collect::<Vec<_>>();
        // The history has no word for filters.
        if self.counts[2][4] > 0 {
            changes.push(json!({"kind":"change","sendFailed":self.counts[2][4]}));
        }
        let [inserted, updated, deleted, ..] = self.counts[4];
        let failed = self.failed + u64::from(done.is_err());
        let stats = json!({"inserted":inserted,"updated":updated,"deleted":deleted,"pushed":pushed,"pushFailed":failed});
        let mut c = self.db.acquire().await.map_err(|_| ())?;
        self.step(&mut c,if done.is_ok(){"finish"}else{"error"},json!({"count":count,"failed":failed,"stats":stats,"summary":{"v":1,"changes":changes}})).await?;
        done.map(|_| stats)
    }
}
pub(super) async fn drain(db: &PgPool) -> Result<bool, ()> {
    let Some(j) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_todoist_request()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(false);
    };
    if j["grant"]["busy"] != true && j["grant"].is_object() {
        Run::new(db, text(&j["actor"]).ok_or(())?, j["grant"].clone())?
            .execute("manual")
            .await?;
    }
    Ok(true)
}
pub(super) async fn poll(db: &PgPool) -> Result<Value, ()> {
    let (mut checked, mut synced, mut failed, mut busy, mut deferred) = (0, 0, 0, 0, 0);
    let mut problems = vec![];
    if settings::credentials("todoist").is_some() {
        let users =
            sqlx::query_scalar::<_, String>("SELECT public.kamille_worker_todoist_targets()")
                .fetch_all(db)
                .await
                .map_err(|_| ())?;
        for user in users {
            checked += 1;
            let Some(grant) = start(db, &user, "scheduled").await? else {
                deferred += 1;
                continue;
            };
            if grant["busy"] == true {
                busy += 1;
                continue;
            }
            let id = text(&grant["run"]).ok_or(())?.parse().map_err(|_| ())?;
            if Run::new(db, &user, grant)?
                .execute("scheduled")
                .await
                .is_err()
            {
                failed += 1;
                problems.push(id)
            } else {
                synced += 1
            }
        }
    }
    super::poll_problem(db, "todoist", problems).await?;
    Ok(json!({"checked":checked,"synced":synced,"failed":failed,"busy":busy,"deferred":deferred}))
}
pub(super) async fn run(db: &PgPool, q: &Queue, job: &Job) -> bullmq::Result<Value> {
    let failed = || bullmq::Error::Unrecoverable("Todoist sync failed".into());
    let d = job.data();
    let user = text(&d["userId"]).ok_or_else(failed)?;
    let trigger = match text(&d["trigger"]) {
        Some("scheduled") => "scheduled",
        Some("open") => "open",
        _ => "push",
    };
    if trigger == "open"
        && (chrono::Utc::now().timestamp_millis() as u64).saturating_sub(job.timestamp()) >= 30000
    {
        return Ok(json!({"deferred":false}));
    }
    let Some(grant) = start(db, user, trigger).await.map_err(|_| failed())? else {
        return Ok(json!({"deferred":false}));
    };
    if grant["busy"] == true {
        let n = d["attempt"].as_u64().unwrap_or(0);
        if n < 10 && trigger != "open" {
            let prefix = if trigger == "scheduled" {
                "todoist-webhook-wait"
            } else {
                "todoist-push-wait"
            };
            q.add(
                "todoist-push",
                json!({"userId":user,"trigger":trigger,"attempt":n+1}),
            )
            .attempts(1)
            .delay(Duration::from_secs(2))
            .deduplication(DeduplicationOptions {
                id: format!("{prefix}:{user}"),
                replace: Some(true),
                keep_last_if_active: Some(true),
                ..Default::default()
            })
            .remove_on_complete(RemoveOnFinish::Count(48))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await?;
        }
        return Ok(json!({"deferred":trigger!="open"}));
    }
    Run::new(db, user, grant)
        .map_err(|_| failed())?
        .execute(trigger)
        .await
        .map_err(|_| failed())?;
    Ok(json!({"deferred":false}))
}

/// One refresh by a sync job, for rehearsals beside requests of the API.
#[cfg(feature = "queue-rehearsal")]
#[expect(clippy::result_unit_err)]
pub async fn rehearse_refresh(
    db: &PgPool,
    writer: Option<PgPool>,
    user: &str,
    origin: String,
) -> Result<String, ()> {
    let grant = start(db, user, "scheduled").await?.ok_or(())?;
    let mut run = Run::new(db, user, grant)?;
    run.writer = writer;
    run.http.fixture(origin);
    let token = run.access(None).await;
    let op = if token.is_ok() { "finish" } else { "error" };
    let _ = run.once(op, json!({"count":0,"failed":0})).await;
    token.map(|(access, _)| access)
}

#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
