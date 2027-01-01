//! The background jobs. The server owns their queue and schedule.
mod spotify;
use kamille_platform::jobs::{poll_problem, prune};
#[cfg(feature = "queue-rehearsal")]
pub use spotify::REHEARSAL;
pub use spotify::{drain, drain_link, poll};
