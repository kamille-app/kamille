//! Types and rules. Nothing here knows a framework or the database, or reads the clock:
//! whoever calls it passes the time.
//!
//! `forecast` and `places` name the fields of Open-Meteo's answers. Which of them count,
//! and what happens when one is missing or odd, is a rule, and a test needs no server for it.
pub(crate) mod forecast;
pub(crate) mod phone;
pub(crate) mod places;
pub(crate) mod weather;
pub(crate) mod whoop;
