//! Types and rules. Nothing here knows a framework, the database or Spotify's API,
//! or reads the clock: whoever calls it passes the time.
use serde::Deserialize;

pub(crate) mod catalog;
pub(crate) mod connection;
pub(crate) mod details;
pub(crate) mod insights;
pub(crate) mod listening;
pub(crate) mod playlists;
pub(crate) mod search;
pub(crate) mod sharing;
pub(crate) mod spotify;
pub(crate) mod sync;
pub(crate) mod time;

/// Encrypted details. Only `outbound` has the key, so a function that needs the
/// text takes another one that opens it.
#[derive(Deserialize)]
pub(crate) struct Sealed {
    pub enc: String,
    pub iv: String,
}
