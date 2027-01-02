//! What the background jobs of several features share.
use crate::database::{command, scalar};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{env, time::Duration};
use tokio::time::timeout;
use uuid::Uuid;

pub mod ends;
pub mod tokens;

/// Delete old rows by one of the rules in `kamille_worker_prune`, in at most
/// `limit` batches. A batch with fewer than `batch` rows is the last one.
pub async fn prune(db: &PgPool, rule: &str, batch: i64, limit: usize) -> Result<i64, sqlx::Error> {
    let mut total = 0;
    for _ in 0..limit {
        let n: i64 = scalar("SELECT public.kamille_worker_prune($1)")
            .bind(rule)
            .fetch_one(db)
            .await?;
        total += n;
        if n < batch {
            break;
        }
    }
    Ok(total)
}

/// Record that these connections could not be synced, and alert the
/// administrators once for the poll if that is turned on.
#[expect(
    clippy::result_unit_err,
    reason = "callers only need to know that it failed"
)]
pub async fn poll_problem(db: &PgPool, provider: &str, problems: Vec<Uuid>) -> Result<(), ()> {
    if !problems.is_empty() {
        let enabled = match env::var("PROBLEM_ALERTS_EMAIL")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "on" => true,
            "off" => false,
            _ => env::var("NODE_ENV").as_deref() == Ok("production"),
        };
        if scalar::<bool>("SELECT public.kamille_worker_poll_problem($1,$2,$3)")
            .bind(provider)
            .bind(problems)
            .bind(enabled)
            .fetch_one(db)
            .await
            .map_err(|_| ())?
            && crate::mail::worker_alert(db, &format!("{provider}-poll"))
                .await
                .is_err()
        {
            tracing::warn!("could not confirm provider poll alert delivery");
        }
    }
    Ok(())
}

/// Record that a job failed for good, and alert the administrators. The name is stored and
/// mailed as it is, so it has to be one from the code: one from a queue can be anything.
pub async fn record_problem(db: &PgPool, name: &'static str) {
    let recorded = command("SELECT public.kamille_worker_failed($1)")
        .bind(name)
        .execute(db);
    if !matches!(timeout(Duration::from_secs(2), recorded).await, Ok(Ok(_))) {
        tracing::warn!(job = name, "could not record terminal failure");
        return;
    }
    let sent = crate::mail::worker_alert(db, name);
    if !matches!(timeout(Duration::from_secs(10), sent).await, Ok(Ok(()))) {
        tracing::warn!(job = name, "could not confirm worker alert delivery");
    }
}

/// Queue the push messages of a notification, one for each device. `add` puts the data
/// of one in the queue, which only the server has. One that fails does not stop the others.
#[expect(
    clippy::result_unit_err,
    reason = "callers only need to know that it failed"
)]
pub async fn alert<F>(item: &Value, add: impl Fn(Value) -> F) -> Result<(), ()>
where
    F: Future<Output = Result<(), ()>>,
{
    let Some(devices) = item["devices"].as_array().filter(|d| !d.is_empty()) else {
        return Ok(());
    };
    let id = |v: &Value| v.as_str().ok_or(())?.parse::<Uuid>().map_err(|_| ());
    let notice = id(&item["notice"])?;
    let at = item["at"].as_i64().ok_or(())?;
    let mut failed = false;
    for device in devices {
        let device = id(device)?;
        failed |= add(json!({"deviceId":device,"notificationId":notice,"at":at}))
            .await
            .is_err();
    }
    if failed { Err(()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, future::ready};

    #[tokio::test]
    async fn a_device_that_fails_does_not_stop_the_others() {
        let [notice, a, b] = [1, 2, 3].map(Uuid::from_u128);
        let asked = RefCell::new(vec![]);
        let item = |devices: Value| json!({"notice":notice,"at":5,"devices":devices});
        let result = alert(&item(json!([a, b])), |data| {
            asked.borrow_mut().push(data);
            ready(if asked.borrow().len() == 1 {
                Err(())
            } else {
                Ok(())
            })
        })
        .await;
        assert_eq!(result, Err(()));
        let message = |device| json!({"deviceId":device,"notificationId":notice,"at":5});
        assert_eq!(asked.take(), [message(a), message(b)]);
        let add = |_| ready(Ok(()));
        assert_eq!(alert(&item(json!([a])), add).await, Ok(()));
        // Without a device nothing else is looked at.
        assert_eq!(alert(&json!({"devices":[]}), add).await, Ok(()));
        assert_eq!(alert(&json!({"devices":[a],"at":5}), add).await, Err(()));
    }
}
