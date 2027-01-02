//! Films and series: the shelf, the diary and the catalogue from TMDB.
//!
//! The statistics, the diary of the app, who sees the shelf and what the dashboards show are here.
//! The rest is still in `api/server`.
mod core;
mod inbound;
mod outbound;
mod service;

pub use inbound::{app::app_routes, web::web_routes};
pub use service::{diary_entry, recent, sharing_of, watches, year_totals};
