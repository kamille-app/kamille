//! One task change at a time per account, and one change at a time per
//! `Idempotency-Key`. The rest wait here, before they take one of the writer
//! connections that all accounts share.
use super::{
    Contract,
    limits::{Bucket, Limits},
};
use crate::{ApiError, User};
use axum::{
    http::{StatusCode, header},
    response::Response,
};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};
use uuid::Uuid;

/// How long a change waits for the one before it, in seconds.
pub(super) const WAIT: u64 = 5;

/// Why a change has no result.
#[derive(Debug, PartialEq)]
pub(super) enum Missed {
    /// The ones before it took too long. The same request can be sent again.
    Busy,
    /// It started and broke off.
    Failed,
}

impl From<sqlx::Error> for Missed {
    /// A change can also wait in the database: for a connection, or for a lock
    /// until PostgreSQL ends the wait (`55P03`) or the statement (`57014`).
    /// That step saved nothing, but one before it can have been committed, or
    /// accepted by Todoist. The key of the request then makes a repeat safe. A
    /// route without a key may only say this while nothing is saved.
    fn from(error: sqlx::Error) -> Self {
        let code = error.as_database_error().and_then(|e| e.code());
        let waited = matches!(error, sqlx::Error::PoolTimedOut)
            || matches!(code.as_deref(), Some("55P03" | "57014"));
        ApiError::log_database_error(error);
        if waited { Self::Busy } else { Self::Failed }
    }
}

impl Missed {
    pub(super) fn app(self) -> Response {
        if self == Self::Failed {
            return Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR);
        }
        let mut response = Contract::App.error(StatusCode::SERVICE_UNAVAILABLE);
        let headers = response.headers_mut();
        headers.insert(header::RETRY_AFTER, WAIT.into());
        response
    }
}

#[derive(Default)]
struct Lanes(Mutex<HashMap<String, Arc<Semaphore>>>);

impl Lanes {
    async fn enter(&self, user: &str, wait: Duration) -> Option<OwnedSemaphorePermit> {
        let lane = {
            let mut lanes = self.0.lock().unwrap();
            // A lane that only this map knows has nobody in it or waiting.
            if lanes.len() >= 1024 && !lanes.contains_key(user) {
                lanes.retain(|_, lane| Arc::strong_count(lane) > 1);
            }
            lanes
                .entry(user.to_owned())
                .or_insert_with(|| Arc::new(Semaphore::new(1)))
                .clone()
        };
        timeout(wait, lane.acquire_owned()).await.ok()?.ok()
    }

    async fn run<T: Send + 'static>(
        &self,
        user: &str,
        wait: Duration,
        change: impl Future<Output = T> + Send + 'static,
    ) -> Result<T, Missed> {
        let permit = self.enter(user, wait).await.ok_or(Missed::Busy)?;
        // A statement goes on in the database after its client has gone. In a
        // task of its own the change keeps the lane until it is really over.
        let task = tokio::spawn(async move {
            let _permit = permit;
            change.await
        });
        task.await.map_err(|_| Missed::Failed)
    }
}

/// Runs a change once the account's earlier ones are over.
pub(super) async fn run<T: Send + 'static>(
    user: &str,
    change: impl Future<Output = T> + Send + 'static,
) -> Result<T, Missed> {
    static LANES: LazyLock<Lanes> = LazyLock::new(Default::default);
    LANES.run(user, Duration::from_secs(WAIT), change).await
}

/// Held by a request for as long as it works with its key.
pub(super) type Turn = Arc<OwnedSemaphorePermit>;

/// Waits for an earlier request with the same key, because the database lets
/// only one of them in. The later one then finds the stored answer.
pub(super) async fn key(user: Option<&User>, key: Uuid) -> Result<Option<Turn>, Response> {
    static KEYS: LazyLock<Lanes> = LazyLock::new(Default::default);
    let Some(user) = user else {
        return Ok(None);
    };
    let name = format!("{key}:{}", user.id);
    let permit = KEYS.enter(&name, Duration::from_secs(WAIT)).await;
    Ok(Some(Arc::new(permit.ok_or_else(|| Missed::Busy.app())?)))
}

/// Counts a request to duplicate several tasks. Past the limit, the seconds
/// until the next one.
pub(super) fn copies(user: &str) -> Option<u64> {
    static COPIES: LazyLock<Limits> = LazyLock::new(Limits::default);
    COPIES.hit(Bucket::Copies(user.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::oneshot;

    const LONG: Duration = Duration::from_secs(5);
    const SHORT: Duration = Duration::from_millis(20);

    #[tokio::test]
    async fn one_account_waits_and_another_does_not() {
        let lanes = Arc::new(Lanes::default());
        let first = lanes.enter("a", LONG).await.unwrap();
        assert!(lanes.enter("a", SHORT).await.is_none());
        assert!(lanes.enter("b", SHORT).await.is_some());
        let next = tokio::spawn({
            let lanes = lanes.clone();
            async move { lanes.run("a", LONG, async { 2 }).await }
        });
        tokio::time::sleep(SHORT).await;
        assert!(!next.is_finished());
        drop(first);
        assert_eq!(next.await.unwrap(), Ok(2));
    }

    #[tokio::test]
    async fn a_change_keeps_the_lane_after_its_request_is_dropped() {
        let lanes = Lanes::default();
        let (finish, finished) = oneshot::channel::<()>();
        let request = lanes.run("a", LONG, async move {
            let _ = finished.await;
        });
        assert!(timeout(SHORT, request).await.is_err());
        assert!(lanes.enter("a", SHORT).await.is_none());
        finish.send(()).unwrap();
        assert!(lanes.enter("a", LONG).await.is_some());
    }

    #[tokio::test]
    async fn a_change_that_breaks_off_is_not_taken_for_a_wait() {
        let lanes = Lanes::default();
        let broken = lanes.run("a", LONG, async { panic!("synthetic") });
        assert_eq!(broken.await, Err::<(), _>(Missed::Failed));
        let _held = lanes.enter("a", LONG).await.unwrap();
        assert_eq!(lanes.run("a", SHORT, async {}).await, Err(Missed::Busy));
        assert_eq!(
            Missed::Failed.app().status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(Missed::Busy.app().headers()[header::RETRY_AFTER], "5");
    }

    #[derive(Debug)]
    struct Refusal(&'static str);
    impl std::fmt::Display for Refusal {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }
    impl std::error::Error for Refusal {}
    impl sqlx::error::DatabaseError for Refusal {
        fn message(&self) -> &str {
            self.0
        }
        fn code(&self) -> Option<std::borrow::Cow<'_, str>> {
            Some(self.0.into())
        }
        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::Other
        }
    }

    #[test]
    fn a_change_that_waited_in_the_database_can_come_back() {
        let refused = |code| sqlx::Error::Database(Box::new(Refusal(code)));
        for error in [
            sqlx::Error::PoolTimedOut,
            refused("55P03"),
            refused("57014"),
        ] {
            assert_eq!(Missed::from(error), Missed::Busy);
        }
        for error in [sqlx::Error::PoolClosed, refused("23505"), refused("40P01")] {
            assert_eq!(Missed::from(error), Missed::Failed);
        }
    }

    #[tokio::test]
    async fn empty_lanes_are_not_kept() {
        let lanes = Lanes::default();
        let busy = lanes.enter("busy", SHORT).await.unwrap();
        for i in 0..1100 {
            drop(lanes.enter(&i.to_string(), SHORT).await.unwrap());
        }
        assert!(lanes.0.lock().unwrap().len() <= 1024);
        assert!(lanes.enter("busy", SHORT).await.is_none());
        drop(busy);
    }

    #[test]
    fn duplicates_of_several_tasks_are_counted_per_account() {
        for _ in 0..10 {
            assert_eq!(copies("copies-a"), None);
        }
        assert!(copies("copies-a").is_some());
        assert_eq!(copies("copies-b"), None);
    }
}
