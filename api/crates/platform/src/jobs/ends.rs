//! Recording that a run of a job is over, or that a person has connected a service.
use super::tokens::{Ended, SAVING, TRY};
use std::time::Duration;
use tokio::time::{Instant, sleep, sleep_until, timeout};
use uuid::Uuid;

/// What became of the end of a run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Recorded<T> {
    /// The database has it, and answered this.
    Done(T),
    /// The run was over at a later try. An earlier one has recorded it, and only its answer got
    /// lost, or something else has ended the run meanwhile.
    Perhaps,
    /// The run was over before this. Something else has ended it, such as a disconnect.
    Over,
    /// The database gave only errors. It shows the run as running until its time is over.
    Lost,
}

/// Records the end of a run, and tries again while the database gives errors. Otherwise people
/// would see a run that goes on, and no other could begin, until the time of the run is over.
///
/// `ended` says that no save of tokens of this run is open any more, because the database takes
/// none after the end. [`Saves::close`](super::tokens::Saves::close) gives it, or
/// [`Saves::none`](super::tokens::Saves::none) for a run that has asked for no tokens.
///
/// `attempt` is one try, and gets the id of the run from `ended`. `None` means that the database
/// knows no such run that goes on.
///
/// The tries take a bit more than a minute at most. So the time limit of the job has to leave
/// that much of the time that the database gives the run, and this has to be outside of it. A
/// save of tokens before it can take as long again.
///
/// The log has a line when the end is lost, with the service and nothing else.
pub async fn record<T, E, F>(
    service: &'static str,
    ended: Ended,
    attempt: impl Fn(Uuid) -> F,
) -> Recorded<T>
where
    F: Future<Output = Result<Option<T>, E>>,
{
    let end = Instant::now() + SAVING;
    let mut again = false;
    loop {
        match timeout(TRY, attempt(ended.run())).await {
            Ok(Ok(Some(answer))) => return Recorded::Done(answer),
            Ok(Ok(None)) if again => return Recorded::Perhaps,
            Ok(Ok(None)) => return Recorded::Over,
            _ if Instant::now() < end => sleep(Duration::from_secs(1)).await,
            _ => {
                tracing::warn!(service, "the end of a run could not be recorded");
                return Recorded::Lost;
            }
        }
        again = true;
    }
}

/// How long the first save of a connection is tried again. Others wait for the same loop, and
/// the database gives a request to a worker only within 20 seconds.
const CONNECTING: Duration = Duration::from_secs(15);

/// Says in the log that a connection may not be saved, also when the program ends before that.
struct Unsaved(Option<&'static str>);
impl Drop for Unsaved {
    fn drop(&mut self) {
        if let Some(service) = self.0 {
            tracing::warn!(service, "a change of a connection may not be saved");
        }
    }
}

/// Saves what a service gave for a person who connects it, and tries again while the database
/// gives errors. The code of the person works only once, so without this they begin again.
///
/// `until` is when the person stops waiting, see
/// [`waits_until`](crate::connections::waits_until). No other try begins after that, and none goes
/// on for longer. The first one always gets its time, because the database may still take it.
///
/// `attempt` is one try. `None` means that the database knows no such request that is open. So
/// after `Perhaps` the connection is most likely there, and only its answer got lost. For `Lost`
/// the log has a line with the service and nothing else, and also when the program ends during
/// the tries. The person gets no answer then.
pub async fn connect<T, E, F>(
    service: &'static str,
    until: Instant,
    attempt: impl Fn() -> F,
) -> Recorded<T>
where
    F: Future<Output = Result<Option<T>, E>>,
{
    let until = until.min(Instant::now() + CONNECTING);
    let mut unsaved = Unsaved(Some(service));
    let mut time = TRY;
    let mut again = false;
    loop {
        if let Ok(Ok(saved)) = timeout(time, attempt()).await {
            unsaved.0 = None;
            return match saved {
                Some(answer) => Recorded::Done(answer),
                None if again => Recorded::Perhaps,
                None => Recorded::Over,
            };
        }
        again = true;
        let next = Instant::now() + Duration::from_secs(1);
        if next >= until {
            return Recorded::Lost;
        }
        sleep_until(next).await;
        time = until - next;
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::tokens::{Saves, tests::logged},
        *,
    };
    use std::cell::Cell;

    const RUN: Uuid = Uuid::from_u128(7);

    /// Runs the tries on a clock that does not wait. Says what became of the end, how many tries
    /// it took and after how many seconds.
    async fn run(attempt: impl AsyncFn(u64) -> Result<Option<u8>, ()>) -> (Recorded<u8>, u64, u64) {
        let (begin, tries) = (Instant::now(), Cell::new(0));
        let recorded = record("Test", Saves::none(RUN), |run| {
            assert_eq!(run, RUN);
            tries.set(tries.get() + 1);
            attempt(tries.get())
        })
        .await;
        (recorded, tries.get(), begin.elapsed().as_secs())
    }

    #[tokio::test(start_paused = true)]
    async fn a_busy_database_gets_another_try() {
        let first = run(async |_| Ok(Some(7))).await;
        assert_eq!(first, (Recorded::Done(7), 1, 0));
        let busy = async |n| if n < 4 { Err(()) } else { Ok(Some(7)) };
        assert_eq!(run(busy).await, (Recorded::Done(7), 4, 3));
        let never = run(async |_| Err(())).await;
        let seconds = SAVING.as_secs();
        assert_eq!(never, (Recorded::Lost, seconds + 1, seconds));
    }

    #[tokio::test(start_paused = true)]
    async fn only_a_later_try_may_find_its_own_end() {
        let over = run(async |_| Ok(None)).await;
        assert_eq!(over, (Recorded::Over, 1, 0));
        let unheard = async |n| if n == 1 { Err(()) } else { Ok(None) };
        assert_eq!(run(unheard).await, (Recorded::Perhaps, 2, 1));
    }

    /// As `run`, for somebody who connects a service and waits for so many more seconds.
    async fn connects(
        waits: u64,
        attempt: impl AsyncFn(u64) -> Result<Option<u8>, ()>,
    ) -> (Recorded<u8>, u64, u64) {
        let (begin, tries) = (Instant::now(), Cell::new(0));
        let connected = connect("Test", begin + Duration::from_secs(waits), || {
            tries.set(tries.get() + 1);
            attempt(tries.get())
        })
        .await;
        (connected, tries.get(), begin.elapsed().as_secs())
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_is_saved_while_the_person_waits() {
        use std::future::pending;
        let busy = async |n| if n < 4 { Err(()) } else { Ok(Some(7)) };
        assert_eq!(connects(32, busy).await, (Recorded::Done(7), 4, 3));
        let unheard = async |n| if n == 1 { Err(()) } else { Ok(None) };
        assert_eq!(connects(32, unheard).await, (Recorded::Perhaps, 2, 1));
        assert_eq!(
            connects(32, async |_| Ok(None)).await,
            (Recorded::Over, 1, 0)
        );
        // Not for longer than 15 seconds, and not when nobody waits any more.
        let never = async |_| Err(());
        assert_eq!(connects(32, never).await, (Recorded::Lost, 15, 14));
        assert_eq!(connects(5, never).await, (Recorded::Lost, 5, 4));
        assert_eq!(connects(0, never).await, (Recorded::Lost, 1, 0));
        // The first try gets its time, and a later one only what is left.
        let silent = async |_| pending().await;
        assert_eq!(connects(32, silent).await, (Recorded::Lost, 1, 20));
        let silent = async |n| if n < 3 { Err(()) } else { pending().await };
        assert_eq!(connects(32, silent).await, (Recorded::Lost, 3, 15));
    }

    /// The program can end before the first try has an answer, or between two tries.
    #[test]
    fn the_log_says_that_a_connection_may_be_lost() {
        let after = |answers: u64| {
            logged(async move {
                let attempt = async |n| if n < answers { Err(()) } else { Ok(Some(7)) };
                let tries = connects(32, attempt);
                let _ = timeout(Duration::from_millis(2_500), tries).await;
            })
        };
        assert_eq!(after(3), "");
        let cut = after(4);
        let line = "a change of a connection may not be saved service=\"Test\"";
        assert!(cut.trim_end().ends_with(line), "{cut}");
        assert_eq!(cut.lines().count(), 1, "{cut}");
        let silent = logged(async {
            let silent = connects(32, async |_| std::future::pending().await);
            let _ = timeout(Duration::from_secs(1), silent).await;
        });
        assert!(silent.trim_end().ends_with(line), "{silent}");
        // It says so once, also when it gives up by itself.
        let given_up = logged(async {
            let _ = connects(5, async |_| Err(())).await;
        });
        assert_eq!(given_up.matches(line).count(), 1, "{given_up}");
    }

    #[cfg(not(feature = "queue-rehearsal"))]
    #[tokio::test(start_paused = true)]
    async fn a_try_without_an_answer_does_not_keep_the_run() {
        use std::future::pending;
        let silent = async |n| if n == 1 { pending().await } else { Ok(Some(7)) };
        assert_eq!(run(silent).await, (Recorded::Done(7), 2, 21));
        // At most this long after the run, whatever the database does.
        let never = run(async |_| pending().await).await;
        assert_eq!(never, (Recorded::Lost, 3, 62));
    }
}
