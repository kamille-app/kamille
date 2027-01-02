//! Recovery and sleep from WHOOP, Apple Health, the calendar and the weather.
//!
//! The weather, the phone data and the private log are here. The rest is still in `api/server`.
mod core;
mod inbound;
mod outbound;
mod service;

pub use inbound::{
    app::app_routes,
    jobs::{erase_phones, finalize_weather},
    web::web_routes,
};
pub use service::{ask_private_log, forecast_for, private_counts, weather_place};
