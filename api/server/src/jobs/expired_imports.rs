//! Imports of books and films that stopped, or that nobody confirmed. It happens in the night of
//! the catalogue, before the old titles go: a title that only such an import had goes with it.
use bullmq::Queue;
use kamille_platform::database::scalar;
use serde_json::Value;
use sqlx::PgPool;
use std::time::Duration;
use tokio::time::timeout;

/// End them, and tell the people whose they are. An alert that the queue does not take is only
/// logged, because the notification is saved.
pub(super) async fn run(db: &PgPool, push: &Queue, send: bool) -> Result<(), ()> {
    let alerts = scalar::<Value>("SELECT * FROM public.kamille_worker_expired_imports($1)")
        .bind(send)
        .fetch_all(db)
        .await
        .map_err(|_| ())?;
    for item in alerts {
        if !matches!(
            timeout(Duration::from_secs(2), super::push::alert(push, &item)).await,
            Ok(Ok(()))
        ) {
            tracing::warn!("could not enqueue import notification");
        }
    }
    Ok(())
}
