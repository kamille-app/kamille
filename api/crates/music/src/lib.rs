//! Listening from Spotify: the cached library, playlists, what the feed shows of
//! them, and the sync.
mod inbound;

pub use inbound::{
    app::{app_routes, music_status},
    feed::{change_feed, spotify_feed},
    jobs::{drain, drain_link, poll},
    web::{dashboard_music, web_routes},
};

// The files below reach these by the paths that they had in the server.
use kamille_platform::{
    database, origin,
    reply::{ApiError, not_found, web_json},
};
use kamille_shared::{
    auth::User,
    dates::iso,
    json,
    text::{js_trim, query_number},
};
mod pagination {
    pub(crate) use kamille_platform::reply::invalid;
    pub(crate) use kamille_shared::pagination::{cursor_issue, limit, param};
}
