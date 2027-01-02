//! Books: shelves, reading dates, ratings and the library at Hardcover.
//!
//! What a person reads of their shelf is here. The rest is still in `api/server`.
mod inbound;

pub use inbound::{
    app::{app_routes, book},
    web::{entry, web_routes},
};
