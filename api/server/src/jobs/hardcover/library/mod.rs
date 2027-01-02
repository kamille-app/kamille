mod pull;
mod send;
mod state;
use super::{account::Session, facts, number, text};
use bullmq::{
    Queue,
    options::DeduplicationOptions,
    types::{BackoffStrategy, RemoveOnFinish},
};
use kamille_platform::settings;
use serde_json::{Value, json};
use sqlx::PgPool;
use state::*;
use std::{collections::HashSet, time::Duration};

struct Run<'a> {
    db: &'a PgPool,
    user: &'a str,
    profile: i32,
    grant: Value,
    cursor: Value,
    full: bool,
    changes: [[u64; 3]; 2],
    failed: u64,
    /// Books and reads that Hardcover does not take.
    refused: [u64; 2],
    /// The entries that this sync added to the shelf there.
    added: HashSet<i32>,
    /// How much was gone there, and is done or added again.
    gone: usize,
    /// Whether the person asked for this sync.
    asked: bool,
    client: Session<'a>,
    requests: usize,
    sent: [u64; 2],
    continuation: bool,
}

async fn call(db: &PgPool, user: &str, op: &str, d: Value) -> Result<Option<Value>, ()> {
    sqlx::query_scalar("SELECT public.kamille_worker_shelf($1,$2,$3)")
        .bind(user)
        .bind(op)
        .bind(d)
        .fetch_one(db)
        .await
        .map_err(|_| ())
}
impl<'a> Run<'a> {
    fn new(db: &'a PgPool, user: &'a str, grant: Value) -> Result<Self, ()> {
        let client = Session::library(db, user, text(&grant["credential"]).ok_or(())?)?;
        let profile = id(&grant["user"]).ok_or(())?;
        let cursor = if grant["cursor"].is_object() {
            grant["cursor"].clone()
        } else {
            json!({})
        };
        Ok(Self {
            db,
            user,
            profile,
            client,
            grant,
            cursor,
            full: false,
            failed: 0,
            refused: [0; 2],
            added: HashSet::new(),
            gone: 0,
            asked: false,
            changes: [[0; 3]; 2],
            requests: 0,
            sent: [0; 2],
            continuation: false,
        })
    }
    async fn query(&mut self, q: &str, vars: Value) -> Result<Value, ()> {
        if self.requests >= 400 {
            return Err(());
        }
        self.requests += 1;
        self.client.query(q, vars).await.map_err(|_| ())
    }
    async fn step(&self, op: &str, mut d: Value) -> Result<Value, ()> {
        if matches!(op, "finish" | "error") {
            self.client.saved().await;
        }
        d["credential"] = self.grant["credential"].clone();
        d["run"] = self.grant["run"].clone();
        call(self.db, self.user, op, d).await?.ok_or(())
    }
    async fn execute(&mut self, push: bool) -> Result<Value, ()> {
        let mut ok = push || self.pull().await.is_ok();
        if ok {
            ok = self.send().await.is_ok() && self.failed == 0
        }
        if !ok {
            if self.refused == [0; 2] {
                self.failed = self.failed.max(1);
            }
            if self.full {
                self.cursor["complete"] = json!(false)
            }
        }
        let changes=["book","reading_session"].into_iter().enumerate().map(|(i,kind)|{
 let [added,updated,removed]=self.changes[i];
 let mut change=json!({"kind":kind,"added":added,"updated":updated,"removed":removed,"sent":self.sent[i]});
 if self.refused[i]>0{change["sendFailed"]=json!(self.refused[i])}
 change
 }).collect::<Vec<_>>();
        let count = self
            .changes
            .iter()
            .flatten()
            .chain(self.sent.iter())
            .sum::<u64>();
        let failed = self.failed + self.refused.iter().sum::<u64>();
        let stats = json!({"requests":self.requests,"failed":failed,"sent":self.sent.iter().sum::<u64>(),"changes":count});
        self.step(if ok{"finish"}else{"error"},json!({"stats":stats,"summary":{"v":1,"changes":changes},"count":count,"failed":failed,"cursor":self.cursor,"full":self.full})).await?;
        ok.then_some(stats).ok_or(())
    }
}
pub(in crate::jobs) fn enabled() -> bool {
    std::env::var("KAMILLE_RUST_HARDCOVER").as_deref() == Ok("1")
}
async fn enqueue(q: &Queue, user: &str, attempt: u64) -> Result<(), ()> {
    let (prefix, delay) = if attempt == 0 {
        ("hardcover-push", 15000)
    } else {
        ("hardcover-push-wait", 30000)
    };
    q.add("hardcover-push", json!({"userId":user,"attempt":attempt}))
        .attempts(1)
        .deduplication(DeduplicationOptions {
            id: format!("{prefix}:{user}"),
            ttl: Some(delay),
            replace: Some(true),
            ..Default::default()
        })
        .delay(Duration::from_millis(delay))
        .remove_on_complete(RemoveOnFinish::Count(48))
        .remove_on_fail(RemoveOnFinish::Count(200))
        .await
        .map_err(|_| ())?;
    Ok(())
}
/// While this key is there, no change here starts a sync of this person. Redis keeps it beside
/// the queue, so every replica sees it. Without it only the protection is lost, never a change.
fn hold(q: &Queue, user: &str) -> String {
    format!("{}:hardcover-hold:{user}", q.keys().base())
}
#[derive(PartialEq)]
enum Reason {
    Push,
    /// The person asks for it.
    Asked,
    Scheduled,
}
async fn sync(
    db: &PgPool,
    q: &Queue,
    user: &str,
    grant: Value,
    reason: Reason,
) -> Result<Value, ()> {
    let push = reason == Reason::Push;
    let Ok(mut run) = Run::new(db, user, grant.clone()) else {
        call(db,user,"error",json!({"credential":grant["credential"],"run":grant["run"],"stats":{},"summary":{"v":1,"changes":[]},"count":0,"failed":1,"cursor":grant["cursor"]})).await?;
        return Err(());
    };
    run.asked = reason == Reason::Asked;
    let result = run.execute(push).await;
    // Every push would take a few more changes for gone, as long as the answers are wrong.
    let mut redis = q.connection().connection();
    let noted = if run.too_much_gone() {
        // A week, for an account that has no scheduled sync any more.
        redis::cmd("SET")
            .arg(hold(q, user))
            .arg(1)
            .arg("EX")
            .arg(7 * 86400)
            .query_async::<()>(&mut redis)
            .await
    } else if reason == Reason::Scheduled && result.is_ok() {
        redis::cmd("DEL")
            .arg(hold(q, user))
            .query_async(&mut redis)
            .await
    } else {
        Ok(())
    };
    if noted.is_err() {
        tracing::warn!("Hardcover push hold unavailable")
    }
    if !push
        && run.changes[0][0] + run.changes[0][1] > 0
        && q.add("hardcover-covers", json!({"userId":user}))
            .attempts(3)
            .backoff(BackoffStrategy::Exponential(30000))
            .remove_on_complete(RemoveOnFinish::Count(48))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await
            .is_err()
    {
        tracing::warn!("Reading cover dispatch unavailable")
    }
    // Without a book that got there, the next push would only try the same ones again.
    if run.continuation && run.sent[0] > 0 && enabled() {
        enqueue(q, user, 0).await?
    }
    result
}
pub(in crate::jobs) async fn push(db: &PgPool, q: &Queue, data: &Value) -> bullmq::Result<Value> {
    let failed = || bullmq::Error::Unrecoverable("Hardcover push failed".into());
    let user = text(&data["userId"]).ok_or_else(failed)?;
    let held: bool = redis::cmd("EXISTS")
        .arg(hold(q, user))
        .query_async(&mut q.connection().connection())
        .await
        .map_err(|_| failed())?;
    // The changes wait for the next scheduled sync.
    if held {
        return Ok(json!({"held":true}));
    }
    let Some(grant) = call(db, user, "start", json!({"trigger":"push"}))
        .await
        .map_err(|_| failed())?
    else {
        return Ok(json!({"skipped":true}));
    };
    if grant["busy"] == true {
        let n = data["attempt"].as_u64().unwrap_or(0);
        if n < 5 {
            enqueue(q, user, n + 1).await.map_err(|_| failed())?
        }
        return Ok(json!({"deferred":true}));
    }
    sync(db, q, user, grant, Reason::Push)
        .await
        .map_err(|_| failed())
}
pub(in crate::jobs) async fn drain(db: &PgPool, q: &Queue) -> Result<bool, ()> {
    let Some(job) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_shelf_request()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(false);
    };
    if !job["grant"].is_null() && job["grant"]["busy"] != true {
        sync(
            db,
            q,
            text(&job["actor"]).ok_or(())?,
            job["grant"].clone(),
            Reason::Asked,
        )
        .await?;
    }
    Ok(true)
}
pub(in crate::jobs) async fn poll(db: &PgPool, q: &Queue) -> Result<Value, ()> {
    let (mut checked, mut synced, mut failed, mut busy, mut deferred) = (0, 0, 0, 0, 0);
    let mut problems = vec![];
    if settings::credentials("hardcover").is_some() {
        let users = sqlx::query_scalar::<_, String>("SELECT public.kamille_worker_shelf_targets()")
            .fetch_all(db)
            .await
            .map_err(|_| ())?;
        for user in users {
            checked += 1;
            let Some(grant) = call(db, &user, "start", json!({"trigger":"scheduled"})).await?
            else {
                deferred += 1;
                continue;
            };
            if grant["busy"] == true {
                busy += 1;
                continue;
            }
            let key = text(&grant["run"]).ok_or(())?.parse().map_err(|_| ())?;
            if sync(db, q, &user, grant, Reason::Scheduled).await.is_ok() {
                synced += 1
            } else {
                failed += 1;
                problems.push(key)
            }
        }
    }
    super::super::poll_problem(db, "hardcover", problems).await?;
    Ok(json!({"checked":checked,"synced":synced,"failed":failed,"busy":busy,"deferred":deferred}))
}

#[cfg(all(test, feature = "queue-rehearsal"))]
pub(super) mod rehearsal;
