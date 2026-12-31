//! One task change at a time per account. The rest wait here, before they take
//! one of the writer connections that all accounts share.
use super::super::limits::{Bucket, Limits};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

/// How long a change waits for the one before it, in seconds.
pub(in crate::public) const WAIT: u64 = 5;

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
    ) -> Option<T> {
        let permit = self.enter(user, wait).await?;
        // A statement goes on in the database after its client has gone. In a
        // task of its own the change keeps the lane until it is really over.
        let task = tokio::spawn(async move {
            let _permit = permit;
            change.await
        });
        task.await.ok()
    }
}

/// Runs a change once the account's earlier ones are over. `None` if they take
/// too long.
pub(in crate::public) async fn run<T: Send + 'static>(
    user: &str,
    change: impl Future<Output = T> + Send + 'static,
) -> Option<T> {
    static LANES: LazyLock<Lanes> = LazyLock::new(Default::default);
    LANES.run(user, Duration::from_secs(WAIT), change).await
}

/// Counts a request to duplicate several tasks. Past the limit, the seconds
/// until the next one.
pub(in crate::public) fn copies(user: &str) -> Option<u64> {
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
        assert_eq!(next.await.unwrap(), Some(2));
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
