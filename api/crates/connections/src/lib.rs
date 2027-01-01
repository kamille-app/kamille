//! Connections to outside services: linking an account, its sync and the history of it.
//!
//! Empty until the code moves here from `api/server`.
mod inbound;

pub use inbound::{app_routes, web_routes};
