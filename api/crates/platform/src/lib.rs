//! Plumbing between the features and the outside world: database access, HTTP
//! replies, the request parts that need both, sending mail, what background jobs
//! share, what several features ask about an account, the site's own addresses and
//! encryption key, and the addresses of outside services.
pub mod connections;
pub mod contract;
pub mod database;
pub mod input;
pub mod integration_key;
pub mod jobs;
pub mod lane;
pub mod mail;
pub mod origin;
pub mod outside;
pub mod preferences;
pub mod reply;
pub mod request;
pub mod settings;
pub mod zones;
