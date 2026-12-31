//! The parts of the API that the binary, its integration tests and its examples
//! share: accounts and sign-in, background jobs, sample data and provider helpers.
pub mod demo;
pub mod identity;
pub mod jobs;
pub mod weather_provider;

pub mod github_app;
pub use kamille_platform::{integration_key, origin};

pub mod todoist_note;
pub mod todoist_refresh;
pub mod todoist_stats;
