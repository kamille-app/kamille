//! Components being checked against the existing gateway before cutover.
//! The private router requires separate gateway and database credentials.
#[cfg(feature = "native-auth")]
pub mod identity;
#[cfg(feature = "native-auth")]
pub mod jobs;
#[cfg(feature = "native-auth")]
pub mod weather_provider;

pub mod github_app;
#[cfg(feature = "native-auth")]
pub mod integration_key;
pub mod origin;

#[cfg(feature = "native-auth")]
pub mod todoist_note;
#[cfg(feature = "native-auth")]
pub mod todoist_stats;
