//! Books: shelves, reading dates, ratings and the library at Hardcover.
//!
//! What a person reads of their shelf is here. The rest is still in `api/server`.
mod core;
mod inbound;
mod outbound;
mod service;

pub use inbound::{app::app_routes, web::web_routes};
pub use service::{Begun, Finish, reading_of, shelf_book, shelf_entry};
