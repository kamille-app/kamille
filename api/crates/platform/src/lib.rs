//! Plumbing between the features and the outside world: database access, HTTP
//! replies, the request parts that need both, sending mail, what background jobs
//! share, what several features ask about an account, files and pictures, the catalogue
//! of books and films, the site's own addresses and encryption key, and the addresses of
//! outside services.
pub mod catalogue;
pub mod connections;
pub mod contract;
pub mod cover_store;
pub mod database;
pub mod effects;
pub mod fetch;
pub mod files;
pub mod input;
pub mod integration_key;
pub mod jobs;
pub mod lane;
pub mod limits;
pub mod mail;
pub mod media_changes;
pub mod media_jobs;
pub mod origin;
pub mod outside;
pub mod pictures;
pub mod posters;
pub mod preferences;
pub mod repeat;
pub mod reply;
pub mod request;
pub mod settings;
#[cfg(any(test, feature = "queue-rehearsal"))]
pub mod stored;
pub mod uploads;
pub mod zones;
