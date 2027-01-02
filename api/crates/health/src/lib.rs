//! Recovery and sleep from WHOOP, Apple Health, the calendar and the weather.
//!
//! Only the weather is here yet. The rest is still in `api/server`.
mod core;
mod inbound;
mod outbound;
mod service;

pub use inbound::{app::app_routes, jobs::finalize_weather, web::web_routes};
pub use service::{forecast_for, weather_place};
