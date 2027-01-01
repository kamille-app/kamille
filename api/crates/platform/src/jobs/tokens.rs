//! Saving tokens that a connected service gives only once.
use std::{future::pending, panic::resume_unwind, time::Duration};
use tokio::time::{Instant, sleep};

/// How long a save is tried again. The jobs share two connections to the database, and
/// another job can keep each of them for 15 seconds.
const SAVING: Duration = Duration::from_secs(if cfg!(feature = "queue-rehearsal") {
    // The stored tests have a save that never works, and should not take a minute longer.
    9
} else {
    45
});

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

/// Saves renewed tokens, and tries again while the database gives errors. A service may end
/// a refresh token when it gives a new one. Then the person would have to connect again if
/// the new one got lost.
///
/// `save` is one try. It says whether the tokens are in the database now, and has to find
/// out itself whether an earlier try has saved them and only its answer got lost. `false`
/// means that nobody wants them any more, because another process has renewed them or the
/// person has connected again. Then nothing more is tried.
///
/// The save goes on when the caller is gone, for example because the time of its job is over.
/// Only the end of the program stops it. The log has a line when tokens are lost, with the
/// service and nothing else.
pub async fn save<F, E>(
    service: &'static str,
    save: impl Fn() -> F + Send + 'static,
) -> Result<bool, E>
where
    F: Future<Output = Result<bool, E>> + Send,
    E: Send + 'static,
{
    let tokens = Unsaved {
        service,
        lost: true,
    };
    let task = tokio::spawn(async move {
        let end = Instant::now() + SAVING;
        loop {
            match save().await {
                Err(_) if Instant::now() < end => sleep(Duration::from_secs(1)).await,
                Err(error) => return Err(error),
                Ok(saved) => {
                    tokens.settled();
                    return Ok(saved);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    };
    use tokio::{runtime::Builder, time::timeout};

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
        saved: bool,
        tries: &Arc<AtomicU64>,
    ) -> impl Fn() -> std::future::Ready<Result<bool, &'static str>> + Send + 'static {
        let (begin, tries) = (Instant::now(), tries.clone());
        move || {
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
            for (seconds, saved) in [(0, true), (5, true), (5, false)] {
                let tries = Arc::default();
                let result = save("Test", busy(seconds, saved, &tries)).await;
                assert_eq!(result, Ok(saved));
                assert_eq!(tries.load(Relaxed), seconds + 1);
            }
        });
        assert_eq!(log, "");
        let log = logged(async {
            let (begin, tries) = (Instant::now(), Arc::default());
            let result = save("Test", busy(u64::MAX, true, &tries)).await;
            assert_eq!(result, Err("busy"));
            assert_eq!(begin.elapsed(), SAVING);
            assert_eq!(tries.load(Relaxed), SAVING.as_secs() + 1);
        });
        assert_eq!(log.matches(LOST).count(), 1, "{log}");
        assert_eq!(log.lines().count(), 1, "{log}");
    }

    #[test]
    fn a_save_outlives_the_job_but_not_the_program() {
        let tries = Arc::default();
        let log = logged(async {
            let save = save("Test", busy(5, true, &tries));
            assert!(timeout(Duration::from_secs(2), save).await.is_err());
            sleep(Duration::from_secs(10)).await;
        });
        assert_eq!((tries.load(Relaxed), log.as_str()), (6, ""));
        let log = logged(async {
            let save = save("Test", busy(u64::MAX, true, &tries));
            assert!(timeout(Duration::from_secs(2), save).await.is_err());
        });
        assert_eq!(log.matches(LOST).count(), 1, "{log}");
    }
}
