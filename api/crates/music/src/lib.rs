//! Listening from Spotify: the cached library, playlists, what the feed shows of
//! them, and the sync.
mod core;
mod inbound;
mod outbound;
mod service;

#[cfg(feature = "queue-rehearsal")]
pub use inbound::jobs::REHEARSAL;
pub use inbound::{
    app::app_routes,
    jobs::{drain, drain_link, poll},
    web::web_routes,
};
pub use service::{dashboard_music, music_status};
