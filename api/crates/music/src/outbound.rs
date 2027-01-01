//! The database. Spotify's API follows when the jobs are sorted.
use crate::core::Malformed;

pub(crate) mod cache;
mod entities;
pub(crate) mod feed;
pub(crate) mod owned;
pub(crate) mod reads;

/// Why something could not be read or saved.
#[derive(Debug)]
pub(crate) enum Error {
    /// The database's own error, whole, so that whoever answers the request can
    /// tell a busy database from a real failure. Its text can hold what a person
    /// typed, so never log or send it.
    Database(sqlx::Error),
    /// The stored data, the key or a setting cannot be used. Waiting does not help.
    Unusable,
}
impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}
impl From<Malformed> for Error {
    fn from(_: Malformed) -> Self {
        Self::Unusable
    }
}
