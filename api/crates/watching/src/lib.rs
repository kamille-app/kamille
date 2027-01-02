//! Films and series: the shelf, the diary and the catalogue from TMDB.
//!
//! The statistics, the diary of the app and who sees the shelf are here. The rest is still in
//! `api/server`.
mod core;
mod inbound;
mod outbound;
mod service;

pub use inbound::{app::app_routes, web::web_routes};
pub use service::{diary_entry, sharing_of, year_totals};
