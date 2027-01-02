//! Types and rules. Nothing here knows a framework or the database, or reads the clock:
//! whoever calls it passes the time.
pub(crate) mod diary;
pub(crate) mod recent;
pub(crate) mod statistics;
