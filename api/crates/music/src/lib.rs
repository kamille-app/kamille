//! Listening from Spotify: the cached library, playlists, what the feed shows of
//! them, and the sync.
mod core;
mod inbound;
mod outbound;
mod service;

pub use inbound::{
    app::app_routes,
    jobs::{drain, drain_link, poll},
    web::web_routes,
};
pub use service::{asked_to_wait, dashboard_music, music_status, next_sync};
