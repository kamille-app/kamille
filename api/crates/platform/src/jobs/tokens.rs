//! Saving tokens that a connected service gives only once.
use serde_json::Value;
use std::{future::pending, panic::resume_unwind, time::Duration};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep, timeout},
};

/// How long a save is tried again. The jobs share two connections to the database, and
/// another job can keep each of them for 15 seconds.
const SAVING: Duration = Duration::from_secs(if cfg!(feature = "queue-rehearsal") {
    // The stored tests have a save that never works, and should not take a minute longer.
    9
} else {
    45
});

/// The most that one try gets. It waits three seconds for a connection and 15 for an answer. A
/// connection that is gone without a word would keep it for much longer.
const TRY: Duration = Duration::from_secs(20);

/// What became of renewed tokens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Saved {
    /// The database has them.
    Done,
    /// The database has newer ones, from another process. Nobody misses these.
    Newer,
    /// They are lost. The database does not answer, or it does not take them any more because the
    /// run is over, or because the person has connected again or disconnected. Many SQL functions
    /// do not say which of these it is, so the log has a line for each.
    Lost,
}
impl Saved {
    /// For a try that changed nothing: `stored` is the `iv` of the access token that the
    /// database has now, if it still tells this run. An earlier try may have saved these tokens,
    /// and only its answer got lost. `tokens` has the new `iv`, and the `old` one that it
    /// replaces.
    pub fn compare(stored: Option<&str>, tokens: &Value) -> Self {
        match stored {
            Some(iv) if tokens["iv"] == iv => Self::Done,
            Some(iv) if tokens["old"] != iv => Self::Newer,
            _ => Self::Lost,
        }
    }
}

/// Says in the log that tokens are lost, also when the program ends before they are saved.
struct Unsaved {
    service: &'static str,
    lost: bool,
}
impl Unsaved {
    fn settled(mut self) {
        self.lost = false;
    }
}
impl Drop for Unsaved {
    fn drop(&mut self) {
        if self.lost {
            tracing::warn!(
                service = self.service,
                "new tokens of a connected service could not be saved"
            );
        }
    }
}

/// The saves of one run of a job. Make it outside of the time limit of the run, if there is
/// one, and `close` it before the database hears that the run is over.
pub struct Saves {
    /// Each open save has a copy. Nothing is ever sent.
    open: mpsc::Sender<()>,
    closed: mpsc::Receiver<()>,
}
impl Default for Saves {
    fn default() -> Self {
        let (open, closed) = mpsc::channel(1);
        Self { open, closed }
    }
}
/// No save of a run is open any more, and none can begin. Only [`Saves::close`] gives this.
/// What records the end of a run takes it, so that nobody forgets to wait.
pub struct Ended(());
impl Saves {
    /// Saves renewed tokens, and tries again while the database gives errors. A service may end
    /// a refresh token when it gives a new one. Then the person would have to connect again if
    /// the new one got lost.
    ///
    /// `attempt` is one try. It has to find out itself whether an earlier one has saved the
    /// tokens, see [`Saved::compare`]. Without an error, nothing more is tried.
    ///
    /// A job that keeps the account locked while it asks the service gives its transaction as
    /// `held`. The first try gets it, and no other. So the account stays locked until the tokens
    /// are saved, and the job cannot wait for itself. Others have `()`.
    ///
    /// The save goes on when the time of the job is over. But the database takes the tokens only
    /// for a run that is not over, so the job has to wait for it with `close`. Only the end of
    /// the program stops a save. The log has a line when tokens are lost, with the service and
    /// nothing else.
    ///
    /// A run waits for its save and does nothing else meanwhile, so it still needs only one
    /// connection to the database at a time.
    pub async fn save<H, F, E>(
        &mut self,
        service: &'static str,
        held: H,
        attempt: impl Fn(Option<H>) -> F + Send + 'static,
    ) -> Result<Saved, E>
    where
        H: Send + 'static,
        F: Future<Output = Result<Saved, E>> + Send,
        E: Send + 'static,
    {
        let tokens = Unsaved {
            service,
            lost: true,
        };
        // Without waiting: the time of the job may be over at the next `await`.
        let open = self.open.clone();
        let task = tokio::spawn(async move {
            let _open = open;
            let end = Instant::now() + SAVING;
            let mut held = Some(held);
            loop {
                let result = timeout(TRY, attempt(held.take())).await;
                match result {
                    Ok(Ok(saved)) => {
                        if saved != Saved::Lost {
                            tokens.settled();
                        }
                        return Ok(saved);
                    }
                    _ if Instant::now() < end => sleep(Duration::from_secs(1)).await,
                    Ok(Err(error)) => return Err(error),
                    Err(_) => return Ok(Saved::Lost),
                }
            }
        });
        match task.await {
            Ok(saved) => saved,
            Err(error) => match error.try_into_panic() {
                Ok(panic) => resume_unwind(panic),
                // The program ends.
                Err(_) => pending().await,
            },
        }
    }
    /// Waits for a save that goes on after the time of the job. Without one this takes no time.
    pub async fn close(self) -> Ended {
        let Self { open, mut closed } = self;
        drop(open);
        // Nothing comes, so this ends with the last copy.
        closed.recv().await;
        Ended(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    };
    use tokio::runtime::Builder;

    const LOST: &str = "new tokens of a connected service could not be saved service=\"Test\"";

    /// What the log says while this runs. All of it is on this thread, also the end of the
    /// runtime.
    fn logged<F: Future<Output = ()>>(run: F) -> String {
        let (log, writer) = std::io::pipe().unwrap();
        let logs = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Mutex::new(writer))
            .finish();
        tracing::subscriber::with_default(logs, || {
            let mut runtime = Builder::new_current_thread();
            let runtime = runtime.enable_time().start_paused(true).build().unwrap();
            runtime.block_on(run);
        });
        std::io::read_to_string(log).unwrap()
    }
    /// Gives errors for so many seconds, and then this answer. Counts the tries.
    fn busy(
        seconds: u64,
        saved: Saved,
        tries: &Arc<AtomicU64>,
    ) -> impl Fn(Option<()>) -> std::future::Ready<Result<Saved, &'static str>> + Send + 'static
    {
        let (begin, tries) = (Instant::now(), tries.clone());
        move |_| {
            tries.fetch_add(1, Relaxed);
            let busy = begin.elapsed().as_secs() < seconds;
            std::future::ready(if busy { Err("busy") } else { Ok(saved) })
        }
    }

    /// The rehearsal has a shorter time. This is the one that counts.
    #[cfg(not(feature = "queue-rehearsal"))]
    #[test]
    fn tokens_get_time_to_be_saved() {
        assert_eq!(SAVING, Duration::from_secs(45));
    }

    #[test]
    fn a_busy_database_gets_another_try() {
        let log = logged(async {
            for (seconds, saved) in [(0, Saved::Done), (5, Saved::Done), (5, Saved::Newer)] {
                let tries = Arc::default();
                let mut saves = Saves::default();
                let result = saves.save("Test", (), busy(seconds, saved, &tries)).await;
                assert_eq!(result, Ok(saved));
                assert_eq!(tries.load(Relaxed), seconds + 1);
            }
        });
        assert_eq!(log, "");
        let log = logged(async {
            let (begin, tries) = (Instant::now(), Arc::default());
            let never = busy(u64::MAX, Saved::Done, &tries);
            let result = Saves::default().save("Test", (), never).await;
            assert_eq!(result, Err("busy"));
            assert_eq!(begin.elapsed(), SAVING);
            assert_eq!(tries.load(Relaxed), SAVING.as_secs() + 1);
        });
        assert_eq!(log.matches(LOST).count(), 1, "{log}");
        assert_eq!(log.lines().count(), 1, "{log}");
    }

    #[test]
    fn the_log_says_when_the_database_takes_them_no_more() {
        let log = logged(async {
            let over = busy(2, Saved::Lost, &Arc::default());
            let result = Saves::default().save("Test", (), over).await;
            assert_eq!(result, Ok(Saved::Lost));
        });
        assert_eq!(log.matches(LOST).count(), 1, "{log}");
        let tokens = json!({"iv":"new","old":"old"});
        for (stored, saved) in [
            (Some("new"), Saved::Done),
            (Some("of another process"), Saved::Newer),
            (Some("old"), Saved::Lost),
            (None, Saved::Lost),
        ] {
            assert_eq!(Saved::compare(stored, &tokens), saved);
        }
    }

    #[cfg(not(feature = "queue-rehearsal"))]
    #[test]
    fn a_try_without_an_answer_does_not_keep_the_run() {
        for (silent, saved, seconds) in [(1, Saved::Done, 21), (9, Saved::Lost, 62)] {
            let log = logged(async {
                let (begin, tries) = (Instant::now(), AtomicU64::new(0));
                let attempt = move |_| {
                    let silent = tries.fetch_add(1, Relaxed) < silent;
                    async move {
                        if silent {
                            pending::<()>().await;
                        }
                        Ok::<_, ()>(Saved::Done)
                    }
                };
                let result = Saves::default().save("Test", (), attempt).await;
                assert_eq!(result, Ok(saved));
                assert_eq!(begin.elapsed(), Duration::from_secs(seconds));
            });
            assert_eq!(log.matches(LOST).count(), usize::from(saved == Saved::Lost));
        }
    }

    #[test]
    fn only_the_first_try_gets_what_the_job_holds() {
        logged(async {
            let held = Arc::new(());
            let (still, tries) = (Arc::downgrade(&held), Arc::new(Mutex::new(vec![])));
            let seen = tries.clone();
            let attempt = move |held: Option<Arc<()>>| {
                // What the first try got is gone before the next one.
                seen.lock()
                    .unwrap()
                    .push((held.is_some(), still.strong_count()));
                async move { held.map_or(Ok(Saved::Done), |_| Err("busy")) }
            };
            let result = Saves::default().save("Test", held, attempt).await;
            assert_eq!(result, Ok(Saved::Done));
            assert_eq!(*tries.lock().unwrap(), [(true, 1), (false, 0)]);
        });
    }

    #[test]
    fn a_run_ends_after_its_save_and_the_program_does_not_wait() {
        let tries = Arc::default();
        let log = logged(async {
            let (begin, mut saves) = (Instant::now(), Saves::default());
            let save = saves.save("Test", (), busy(5, Saved::Done, &tries));
            assert!(timeout(Duration::from_millis(2500), save).await.is_err());
            assert_eq!(tries.load(Relaxed), 3);
            saves.close().await;
            assert_eq!(begin.elapsed(), Duration::from_secs(5));
            // Without an open save nobody waits.
            Saves::default().close().await;
            assert_eq!(begin.elapsed(), Duration::from_secs(5));
        });
        assert_eq!((tries.load(Relaxed), log.as_str()), (6, ""));
        let log = logged(async {
            let mut saves = Saves::default();
            let save = saves.save("Test", (), busy(u64::MAX, Saved::Done, &tries));
            assert!(timeout(Duration::from_secs(2), save).await.is_err());
        });
        assert_eq!(log.matches(LOST).count(), 1, "{log}");
    }
}
