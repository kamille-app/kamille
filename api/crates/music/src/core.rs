//! Types and rules. Nothing here knows a framework, the database or Spotify's API.
pub(crate) mod details;
pub(crate) mod insights;
pub(crate) mod listening;
pub(crate) mod playlists;
pub(crate) mod search;
pub(crate) mod sharing;
pub(crate) mod time;

/// Stored data that does not have the expected form.
#[derive(Debug)]
pub(crate) struct Malformed;
