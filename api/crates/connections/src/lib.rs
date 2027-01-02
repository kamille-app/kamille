//! Connections to outside services: linking an account, its sync and the history of it.
//!
//! The history of the syncs is here. The rest is still in `api/server`.
mod inbound;

pub use inbound::{
    app::app_routes,
    history::{describe, name},
    web::web_routes,
};
