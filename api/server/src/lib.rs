//! The parts of the API that the binary, its integration tests and its examples
//! share: accounts and sign-in, background jobs and provider helpers.
// By feature, as in main.rs.

// The server itself, or several features
pub mod jobs;
pub mod start;
pub use kamille_platform::{integration_key, origin};

// productivity
pub mod todoist_note;
pub mod todoist_refresh;
pub mod todoist_stats;

// identity
pub mod identity;
