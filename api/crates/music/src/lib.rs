//! Listening from Spotify: the cached library, playlists, what the feed shows of
//! them, and the sync.
mod core;
mod inbound;
mod outbound;

#[cfg(feature = "queue-rehearsal")]
pub use inbound::jobs::REHEARSAL;
pub use inbound::{
    app::{app_routes, music_status},
    jobs::{drain, drain_link, poll},
    web::{dashboard_music, web_routes},
};
