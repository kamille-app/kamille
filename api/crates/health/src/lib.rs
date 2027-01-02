//! Recovery and sleep from WHOOP, Apple Health, the calendar and the weather.
//!
//! The weather, the phone data, the private log and what people see of the WHOOP days are here.
//! The rest is still in `api/server`: the jobs of WHOOP, and the calendar.
mod core;
mod inbound;
mod outbound;
mod service;

pub use inbound::{
    app::app_routes,
    jobs::{erase_phones, finalize_weather},
    web::web_routes,
};
pub use service::{
    ask_private_log, ask_whoop, forecast_for, private_counts, weather_place, whoop_badges,
    whoop_recoveries, whoop_week,
};
