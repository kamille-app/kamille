//! What the code says in the log during a test.
use std::{io::PipeReader, sync::Mutex};
use tracing::{
    Dispatch,
    subscriber::{DefaultGuard, NoSubscriber, set_default},
};

/// Collects what this thread logs.
///
/// `tracing` remembers for each line of code whether anybody wants to hear it. While
/// there is only one subscriber, the thread that comes to a line first answers that for
/// all. In a run of all tests that can be another test, which has no subscriber, and then
/// the line stays silent here too. So there is always a second subscriber, which wants
/// nothing: with two of them, `tracing` asks both, whichever thread comes first.
pub(super) struct Logs {
    written: PipeReader,
    here: DefaultGuard,
    _second: Dispatch,
}

impl Logs {
    pub(super) fn collect() -> Self {
        let _second = Dispatch::new(NoSubscriber::default());
        let (written, writer) = std::io::pipe().unwrap();
        let logs = tracing_subscriber::fmt().with_writer(Mutex::new(writer));
        Self {
            written,
            here: set_default(logs.finish()),
            _second,
        }
    }

    /// Everything since the start. Nothing is collected after this.
    pub(super) fn text(self) -> String {
        drop(self.here);
        std::io::read_to_string(self.written).unwrap()
    }
}

#[test]
fn a_line_that_another_thread_logs_first_is_still_collected() {
    let line = || tracing::warn!("a line of two threads");
    let logs = Logs::collect();
    std::thread::spawn(line).join().unwrap();
    line();
    let text = logs.text();
    assert_eq!(text.matches("a line of two threads").count(), 1, "{text}");
}
