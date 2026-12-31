//! Plumbing between the features and the outside world: database access, HTTP
//! replies, and the request parts that need both.
pub mod database;
pub mod reply;
pub mod settings;
pub mod stats_period;
pub mod zones;
