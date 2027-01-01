//! The background jobs. The server owns their queue and schedule.
mod spotify;
use kamille_platform::jobs::{poll_problem, prune};
pub use spotify::{drain, drain_link, poll};
