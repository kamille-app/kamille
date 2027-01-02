mod pull;
mod send;
mod state;
use super::{account::Session, facts, number, text};
use kamille_platform::settings;
use serde_json::{Value, json};
use sqlx::PgPool;
use state::*;
use std::collections::HashSet;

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
/// Whether pushes of a person may start.
#[derive(Clone, Copy)]
pub(in crate::jobs) enum Pushes {
    Wait,
    Go,
}
/// What the caller does after a sync, in this order.
pub(in crate::jobs) struct Follow {
    pub pushes: Option<Pushes>,
    /// Look for the covers of this person.
    pub covers: bool,
    /// Push again, for what did not fit into this one.
    pub push: bool,
}
pub(in crate::jobs) struct Ended {
    pub result: Result<Value, ()>,
    pub follow: Follow,
}
pub(in crate::jobs) enum Push {
    /// There is nothing to push to.
    Skipped,
    /// Another sync of this person runs.
    Busy,
    Ended(Ended),
}
pub(in crate::jobs) enum Asked {
    Nobody,
    /// The person cannot have a sync now.
    Nothing,
    Ended(String, Ended),
}
#[derive(PartialEq)]
enum Reason {
    Push,
    /// The person asks for it.
    Asked,
    Scheduled,
}
/// Fails without anything to follow if nothing could begin.
async fn sync(db: &PgPool, user: &str, grant: Value, reason: Reason) -> Result<Ended, ()> {
    let push = reason == Reason::Push;
    let Ok(mut run) = Run::new(db, user, grant.clone()) else {
        call(db,user,"error",json!({"credential":grant["credential"],"run":grant["run"],"stats":{},"summary":{"v":1,"changes":[]},"count":0,"failed":1,"cursor":grant["cursor"]})).await?;
        return Err(());
    };
    run.asked = reason == Reason::Asked;
    let result = run.execute(push).await;
    // Every push would take a few more changes for gone, as long as the answers are wrong.
    let pushes = if run.too_much_gone() {
        Some(Pushes::Wait)
    } else if reason == Reason::Scheduled && result.is_ok() {
        Some(Pushes::Go)
    } else {
        None
    };
    let follow = Follow {
        pushes,
        covers: !push && run.changes[0][0] + run.changes[0][1] > 0,
        // Without a book that got there, the next push would only try the same ones again.
        push: run.continuation && run.sent[0] > 0,
    };
    Ok(Ended { result, follow })
}
pub(in crate::jobs) async fn push(db: &PgPool, user: &str) -> Result<Push, ()> {
    let Some(grant) = call(db, user, "start", json!({"trigger":"push"})).await? else {
        return Ok(Push::Skipped);
    };
    if grant["busy"] == true {
        return Ok(Push::Busy);
    }
    sync(db, user, grant, Reason::Push).await.map(Push::Ended)
}
/// The next sync that a person asked for.
pub(in crate::jobs) async fn asked(db: &PgPool) -> Result<Asked, ()> {
    let Some(job) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_shelf_request()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(Asked::Nobody);
    };
    if job["grant"].is_null() || job["grant"]["busy"] == true {
        return Ok(Asked::Nothing);
    }
    let user = text(&job["actor"]).ok_or(())?;
    let ended = sync(db, user, job["grant"].clone(), Reason::Asked).await?;
    Ok(Asked::Ended(user.into(), ended))
}
/// Sync every account whose turn it is. `follow` runs after each one and before the next, so
/// that what is done stays done when a later one stops the poll. If it fails, so did the account.
pub(in crate::jobs) async fn poll<F>(
    db: &PgPool,
    follow: impl Fn(String, Follow) -> F + Send,
) -> Result<Value, ()>
where
    F: Future<Output = Result<(), ()>> + Send,
{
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
            let done = match sync(db, &user, grant, Reason::Scheduled).await {
                Ok(ended) => follow(user, ended.follow).await.is_ok() && ended.result.is_ok(),
                Err(()) => false,
            };
            if done {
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
