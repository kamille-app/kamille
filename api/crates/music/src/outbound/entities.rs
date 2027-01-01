//! One file per view, with the columns that a query here reads and the reader may
//! see. Nothing is ever inserted through them. The keys only tell SeaORM which
//! columns identify a row. `kamille-platform` tests that the reader may see them.
pub(super) mod connection;
pub(super) mod playlists;
pub(super) mod plays;
