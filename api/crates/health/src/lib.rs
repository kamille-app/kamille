//! Recovery and sleep from WHOOP, Apple Health, the calendar and the weather.
//!
//! Only the weather is here yet. The rest is still in `api/server`.
mod inbound;

pub use inbound::{
    app::app_routes, forecast::forecast, jobs::finalize_weather, saved::temperature_unit,
    web::web_routes,
};
