//! What the background jobs of several features share.
use crate::database::scalar;
use sqlx::PgPool;
use std::env;
use uuid::Uuid;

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
