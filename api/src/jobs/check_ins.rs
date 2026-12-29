//! The API owns the nutrition calculator. The worker owns eligibility,
//! the notification claim and the delayed, deterministic delivery jobs.
use bullmq::{
    Queue,
    types::{BackoffStrategy, RemoveOnFinish},
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

pub trait Plans: Send + Sync + 'static {
    fn refresh(
        &self,
        user: &str,
        today: NaiveDate,
    ) -> impl Future<Output = Result<Option<(Uuid, NaiveDate)>, ()>> + Send;
}

async fn announce(
    db: &PgPool,
    q: &Queue,
    user: &str,
    id: Uuid,
    week: NaiveDate,
) -> Result<bool, ()> {
    let mut tx = db.begin().await.map_err(|_| ())?;
    let claimed = sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_announce($1,$2,$3)")
        .bind(user)
        .bind(id)
        .bind(week)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ())?;
    if !claimed {
        return Ok(false);
    }
    // Match Bun's two-second enqueue deadline inside the claim transaction.
    // A partially queued job outlives rollback, but its consumer requires a
    // matching committed notified_for and pending status before sending.
    tokio::time::timeout(Duration::from_secs(2), async {
        for channel in ["push", "email"] {
            q.add(
                "check-in-alert",
                json!({"userId":user,"checkInId":id,"week":week,"channel":channel}),
            )
            .job_id(format!("check-in-alert-{id}-{week}-{channel}"))
            .attempts(5)
            .backoff(BackoffStrategy::Exponential(60000))
            .delay(Duration::from_secs(10))
            .remove_on_complete(RemoveOnFinish::Count(0))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await
            .map_err(|_| ())?;
        }
        Ok::<(), ()>(())
    })
    .await
    .map_err(|_| ())??;
    tx.commit().await.map_err(|_| ())?;
    Ok(true)
}

pub(super) async fn run(db: &PgPool, q: &Queue, plans: &impl Plans) -> Result<Value, ()> {
    let rows = sqlx::query_as::<_, (String, NaiveDate, bool)>(
        "SELECT * FROM public.kamille_worker_check_ins()",
    )
    .fetch_all(db)
    .await
    .map_err(|_| ())?;
    let checked = rows.len();
    let (mut refreshed, mut notified, mut failed) = (0, 0, 0);
    for (user, today, due) in rows {
        if !due {
            continue;
        }
        match plans.refresh(&user, today).await {
            Ok(Some((id, week))) => {
                refreshed += 1;
                match announce(db, q, &user, id, week).await {
                    Ok(true) => notified += 1,
                    Ok(false) => {}
                    Err(()) => failed += 1,
                }
            }
            Ok(None) => {}
            Err(()) => failed += 1,
        }
    }
    if failed > 0 {
        tracing::warn!(failed, "weekly check-in failures");
        super::record_problem(db, "check-in-notify").await;
    }
    Ok(json!({"checked":checked,"refreshed":refreshed,"notified":notified,"failed":failed}))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Alert {
    user_id: String,
    check_in_id: Uuid,
    week: NaiveDate,
    channel: String,
    #[serde(default)]
    sending: bool,
}

pub(super) async fn alert(
    db: &PgPool,
    push: &Queue,
    job: &mut bullmq::Job,
    enabled: bool,
) -> bullmq::Result<Value> {
    use crate::identity::{Delivery, check_in_email};
    let dropped = json!({"outcome":"dropped"});
    let done = json!({"outcome":"done"});
    let Ok(Alert {
        user_id,
        check_in_id,
        week,
        channel,
        sending,
    }) = serde_json::from_value(job.data().clone())
    else {
        return Ok(dropped);
    };
    if !matches!(channel.as_str(), "push" | "email")
        || job.id() != format!("check-in-alert-{check_in_id}-{week}-{channel}")
    {
        return Ok(dropped);
    }
    let retry = || bullmq::Error::ProcessingError("check-in delivery unavailable".into());
    let row = sqlx::query_as::<_, (Option<String>, Option<Uuid>, Vec<Uuid>)>(
        "SELECT * FROM public.kamille_worker_check_alert($1,$2,$3,$4)",
    )
    .bind(user_id)
    .bind(check_in_id)
    .bind(week)
    .bind(&channel)
    .fetch_optional(db)
    .await
    .map_err(|_| retry())?;
    let Some((address, notice, devices)) = row else {
        return Ok(dropped);
    };
    if channel == "push" {
        let Some(notice) = notice else {
            return Ok(dropped);
        };
        if !enabled {
            return Ok(done);
        }
        let at = chrono::Utc::now().timestamp_millis();
        for device in devices {
            // Deterministic IDs suppress duplicates if a partial fanout retries.
            push.add(
                "push-alert",
                json!({"deviceId":device,"notificationId":notice,"at":at}),
            )
            .job_id(format!("weekly-{check_in_id}-{week}-{device}"))
            .attempts(6)
            .backoff(BackoffStrategy::Custom("asked".into()))
            .remove_on_complete(RemoveOnFinish::Count(100))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await
            .map_err(|_| retry())?;
        }
        return Ok(done);
    }
    if sending {
        return Ok(json!({"outcome":"interrupted"}));
    }
    let Some(address) = address else {
        return Ok(done);
    };
    // If the worker crashes after the provider accepts mail, a stalled
    // delivery must never replay it. Clear only on a definite refusal.
    let mut data = job.data().clone();
    data["sending"] = json!(true);
    job.update_data(data.clone()).await.map_err(|_| retry())?;
    match check_in_email(&address).await {
        Delivery::Sent => Ok(done),
        Delivery::Permanent | Delivery::Suppressed => Ok(json!({"outcome":"undeliverable"})),
        Delivery::Unknown => Err(bullmq::Error::Unrecoverable(
            "check-in delivery uncertain".into(),
        )),
        Delivery::NotSent => {
            data["sending"] = json!(false);
            job.update_data(data).await.map_err(|_| retry())?;
            Err(retry())
        }
    }
}
