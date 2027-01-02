//! Connections to outside services: linking an account, its sync and the history of it.
//!
//! The history of the syncs is here. The rest is still in `api/server`.
mod core;
mod inbound;
mod outbound;
mod service;

pub use inbound::{app::app_routes, web::web_routes};
pub use service::{service_name, sync_problems};
