//! Components being checked against the existing gateway before cutover.
//! The private router requires separate gateway and database credentials.
pub mod identity;
pub mod jobs;
pub mod weather_provider;

pub mod github_app;
pub use kamille_platform::{integration_key, origin};

pub mod todoist_note;
pub mod todoist_refresh;
pub mod todoist_stats;
