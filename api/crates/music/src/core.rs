//! Types and rules. Nothing here knows a framework or the database, or reads the clock:
//! whoever calls it passes the time. Nothing here sends a request or knows the addresses
//! of Spotify's API. The links to its website, which people open, are made here.
//!
//! `catalog`, `sync` and `answers` name the fields of Spotify's answers. Which of them
//! count, and what happens when one is missing or odd, is a rule, and a test needs no
//! server for it.
use serde::Deserialize;

pub(crate) mod answers;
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
