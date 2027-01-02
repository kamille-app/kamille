//! Connections to outside services: linking an account, its sync and the history of it.
//!
//! How the connections are and the history of the syncs are here. The rest is still in
//! `api/server`: asking for a sync, and everything that changes a connection.
mod core;
mod inbound;
mod outbound;
mod service;

pub use inbound::{
    app::app_routes, connections::connections, directory::available, web::web_routes,
};
pub use service::{Answer, Asked, Erased, service_name, sync_problems};
