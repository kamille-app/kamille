//! One readiness answer shared between all callers of `/readyz`.
use axum::http::Uri;
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::Mutex,
    time::{Instant, timeout},
};

/// How long callers reuse an answer, healthy or not.
const REUSE: Duration = Duration::from_secs(2);
/// A check that takes longer counts as not ready.
const LIMIT: Duration = Duration::from_secs(3);
/// PostgreSQL stops a statement of the check a little earlier. The check can then
/// still read that error, and its connection returns to the pool.
pub(super) const STATEMENTS: Duration = Duration::from_millis(2800);

#[derive(Default)]
pub(super) struct Readiness(Arc<Mutex<Option<(Instant, bool)>>>);

impl Readiness {
    /// Return the last answer while it is recent. Otherwise one caller starts
    /// `check` and everyone who arrives meanwhile waits for its answer.
    pub(super) async fn get<F>(&self, fresh: bool, check: impl FnOnce() -> F) -> bool
    where
        F: Future<Output = bool> + Send + 'static,
    {
        let mut last = self.0.clone().lock_owned().await;
        if let Some((at, ready)) = *last
            && !fresh
            && at.elapsed() < REUSE
        {
            return ready;
        }
        // This stays if the check panics.
        *last = Some((Instant::now(), false));
        let check = check();
        // The task owns the lock. A caller that hangs up neither cancels the
        // check nor lets the next one start a second check beside it.
        tokio::spawn(async move {
            let ready = timeout(LIMIT, check).await.unwrap_or(false);
            *last = Some((Instant::now(), ready));
            ready
        })
        .await
        .unwrap_or(false)
    }
}

/// `/readyz?fresh` skips the shared answer, for rehearsals that change grants
/// and look at the effect at once. A normal build ignores it.
pub(super) fn fresh(uri: &Uri) -> bool {
    cfg!(feature = "queue-rehearsal") && uri.query() == Some("fresh")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use tokio::time::{advance, sleep};

    #[derive(Default)]
    struct Fake {
        readiness: Readiness,
        runs: Arc<AtomicUsize>,
        broken: Arc<AtomicBool>,
    }
    impl Fake {
        async fn ask(&self, fresh: bool) -> bool {
            self.readiness
                .get(fresh, || {
                    let (runs, broken) = (self.runs.clone(), self.broken.clone());
                    async move {
                        runs.fetch_add(1, SeqCst);
                        let ready = !broken.load(SeqCst);
                        sleep(Duration::from_millis(50)).await;
                        ready
                    }
                })
                .await
        }
        fn runs(&self) -> usize {
            self.runs.load(SeqCst)
        }
    }

    async fn burst(fake: &Arc<Fake>, expected: bool) {
        let callers: Vec<_> = (0..50)
            .map(|_| {
                let fake = fake.clone();
                tokio::spawn(async move { fake.ask(false).await })
            })
            .collect();
        for caller in callers {
            assert_eq!(caller.await.unwrap(), expected);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_burst_runs_one_check() {
        let fake = Arc::new(Fake::default());
        burst(&fake, true).await;
        assert_eq!(fake.runs(), 1);
        burst(&fake, true).await;
        assert_eq!(fake.runs(), 1);
        advance(REUSE).await;
        burst(&fake, true).await;
        assert_eq!(fake.runs(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn failure_and_recovery_show_after_the_reuse_time() {
        let fake = Arc::new(Fake::default());
        assert!(fake.ask(false).await);
        fake.broken.store(true, SeqCst);
        advance(REUSE - Duration::from_millis(1)).await;
        assert!(fake.ask(false).await);
        advance(Duration::from_millis(1)).await;
        burst(&fake, false).await;
        assert_eq!(fake.runs(), 2);
        // A failure is shared for as long as a success.
        fake.broken.store(false, SeqCst);
        burst(&fake, false).await;
        assert_eq!(fake.runs(), 2);
        advance(REUSE).await;
        burst(&fake, true).await;
        assert_eq!(fake.runs(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn a_caller_that_leaves_does_not_restart_the_check() {
        let fake = Fake::default();
        for _ in 0..10 {
            assert!(
                timeout(Duration::from_millis(1), fake.ask(false))
                    .await
                    .is_err()
            );
        }
        assert!(fake.ask(false).await);
        assert_eq!(fake.runs(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_check_that_hangs_or_panics_is_not_ready() {
        let readiness = Readiness::default();
        let start = Instant::now();
        assert!(!readiness.get(false, std::future::pending).await);
        assert_eq!(start.elapsed(), LIMIT);
        advance(REUSE).await;
        assert!(!readiness.get(false, || async { panic!("expected") }).await);
        assert!(!readiness.get(false, || async { true }).await);
        advance(REUSE).await;
        assert!(readiness.get(false, || async { true }).await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_fresh_check_exists_only_in_rehearsal_builds() {
        let fake = Fake::default();
        assert!(fake.ask(false).await);
        fake.broken.store(true, SeqCst);
        assert!(!fake.ask(true).await);
        assert!(!fake.ask(false).await);
        assert_eq!(fake.runs(), 2);
        for (uri, asks) in [
            ("/readyz?fresh", true),
            ("/readyz", false),
            ("/readyz?x", false),
        ] {
            let uri = uri.parse().unwrap();
            assert_eq!(fresh(&uri), asks && cfg!(feature = "queue-rehearsal"));
        }
    }
}
