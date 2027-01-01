//! What calls this crate: routes and jobs.
pub mod app;
pub mod jobs;
pub mod web;

/// Whether to keep and show where plays come from and whose the playlists are.
fn insights_on() -> bool {
    std::env::var("SPOTIFY_INSIGHTS").as_deref() != Ok("off")
}
