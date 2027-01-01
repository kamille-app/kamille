//! Ends the access at WHOOP after a disconnect, and forgets its keys. The days and measurements
//! of the person are gone by then, and they have their answer.
use super::*;
use kamille_platform::database::record;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::SystemTime,
};

/// How long the keys of a disconnect can stay while WHOOP does not work. The guide promises two
/// hours, and another disconnect can keep the one who looks after this for some minutes.
const KEPT: Duration = Duration::from_secs(115 * 60);
/// The pause after the database could not delete them.
const PAUSE: Duration = Duration::from_secs(300);

/// The account, and the mark of its disconnect.
type Mark = (Uuid, String);
/// A disconnect whose keys are still there.
struct Left {
    /// They are deleted then, whatever came of the tries.
    until: SystemTime,
    /// WHOOP is not asked any more.
    over: bool,
    /// How often the database could not delete them.
    failures: u8,
}
/// The database does not say when a disconnect was, so only the process that has seen it knows.
/// Of any other, after a new start for instance, WHOOP is asked once more, and the keys go.
static LEFT: LazyLock<Mutex<HashMap<Mark, Left>>> = LazyLock::new(Default::default);

/// A person has disconnected at this time.
pub(super) fn begin(account: Uuid, mark: &str, now: SystemTime) {
    let left = Left {
        until: now + KEPT,
        over: false,
        failures: 0,
    };
    let mut all = LEFT.lock().unwrap();
    all.entry((account, mark.into())).or_insert(left);
}

/// The accounts that take part in a poll, with the mark of those who have disconnected.
pub(super) async fn targets(db: &PgPool) -> Result<Vec<(Uuid, Option<String>)>> {
    let sql = "SELECT * FROM public.kamille_worker_whoop_targets()";
    Ok(record(sql).fetch_all(db).await?)
}

impl Run<'_> {
    /// Asks WHOOP to end the access. `Auth` and `Sealed` mean that there is nothing to ask with.
    async fn revoke(&mut self) -> Result<()> {
        let access = match self.token(None).await {
            Ok(access) => access,
            Err(e) => self.unsaved.take().ok_or(e)?,
        };
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            match self.step("read", json!({})).await {
                // The person has deleted the whole account, and WHOOP still has to know.
                Err(Error::Stale) if !self.connected().await? => {}
                // Somebody who has connected again must not lose the new access.
                read => drop(read?),
            }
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
    async fn connected(&self) -> Result<bool> {
        let targets = targets(self.db).await?;
        Ok(targets.contains(&(self.account, None)))
    }
}

/// Asks WHOOP to end the access, and deletes the keys if nobody has to ask again.
pub(super) async fn finish(db: &PgPool, api: &Provider, account: Uuid, mark: String) {
    let left = (account, mark);
    let now = SystemTime::now();
    let (over, kept) = match LEFT.lock().unwrap().get(&left) {
        Some(left) => (left.over, left.until > now),
        None => (false, false),
    };
    if over {
        return forget(db, left, Saves::none(account)).await;
    }
    let mut saves = Saves::of(account);
    let mut job = Run {
        db,
        api,
        account,
        claim: json!({"mark":left.1}),
        access: String::new(),
        unsaved: None,
        saves: &mut saves,
    };
    let asked = job.revoke().await;
    let ended = saves.close().await;
    match asked {
        // This can pass, and without the keys nobody could ask again.
        Err(Error::Failed | Error::Rate) if kept => return,
        Err(Error::Failed | Error::Rate) => not_asked(),
        Ok(()) | Err(Error::Auth | Error::Sealed | Error::Stale) => {}
    }
    forget(db, left, ended).await;
}
fn not_asked() {
    tracing::warn!("WHOOP could not be asked to end an access");
}

/// Deletes the keys. WHOOP is never asked after this, also if the database has to be told again.
pub(super) async fn forget(db: &PgPool, left: Mark, ended: Ended) {
    let erased = end(db, left.0, "erase", json!({"mark":left.1}), &ended).await;
    let failures = {
        let mut all = LEFT.lock().unwrap();
        // `Stale` means that the mark is gone: the person has connected again, for instance.
        if matches!(erased, Ok(_) | Err(Error::Stale)) {
            all.remove(&left);
            return;
        }
        let before = all.get(&left).map_or(0, |left| left.failures);
        let failures = before.saturating_add(1);
        let again = Left {
            until: SystemTime::now() + PAUSE,
            over: true,
            failures,
        };
        all.insert(left, again);
        failures
    };
    if failures >= 3 {
        crate::jobs::record_problem(db, "whoop-poll").await
    }
}

/// Deletes the keys whose time is over. This does not wait for a poll.
pub(super) async fn due(db: &PgPool) {
    let now = SystemTime::now();
    let due: Vec<_> = {
        let all = LEFT.lock().unwrap();
        let due = all.iter().filter(|(_, left)| left.until <= now);
        due.map(|(mark, left)| (mark.clone(), left.over)).collect()
    };
    for (left, over) in due {
        if !over {
            not_asked();
        }
        let ended = Saves::none(left.0);
        forget(db, left, ended).await;
    }
}
/// Deletes the keys of everybody who has disconnected. Without the settings of WHOOP, or the
/// key that opens the tokens, nobody can ask it anyway.
pub(super) async fn forget_all(db: &PgPool) -> Result<()> {
    for (account, mark) in targets(db).await? {
        if let Some(mark) = mark {
            not_asked();
            forget(db, (account, mark), Saves::none(account)).await;
        }
    }
    Ok(())
}

/// Lets time pass for what this process knows.
#[cfg(all(test, feature = "queue-rehearsal"))]
pub(super) fn pass(time: Duration) {
    for left in LEFT.lock().unwrap().values_mut() {
        left.until -= time;
    }
}
