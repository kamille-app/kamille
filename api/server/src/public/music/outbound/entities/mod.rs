//! One file per view. They are views, so nothing is ever inserted through these,
//! and the reader login could not do it. The keys only tell SeaORM which columns
//! identify a row.
pub mod connection;
pub mod playlists;
pub mod plays;
