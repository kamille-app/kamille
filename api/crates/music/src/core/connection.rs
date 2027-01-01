//! How the connection to Spotify is.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// As the SQL function `kamille_api_music_cache` describes it. Its times are text.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    status: String,
    problem: Option<String>,
    can_read_liked_songs: bool,
    last_synced_at: Option<String>,
    is_syncing: bool,
    can_sync_at: Option<String>,
}
impl Status {
    /// When a sync can be asked for again, if not now.
    pub(crate) fn next_sync(self) -> Option<String> {
        self.can_sync_at
    }
    /// Until when Spotify asked Kamille to wait. No sync starts before that. Without this
    /// problem `can_sync_at` is only the minute after a sync by hand.
    pub(crate) fn asked_to_wait(&self) -> Option<&str> {
        let asked = self.problem.as_deref() == Some("rate_limited");
        self.can_sync_at.as_deref().filter(|_| asked)
    }
    fn not_connected() -> Self {
        Self {
            status: "not_connected".into(),
            problem: None,
            can_read_liked_songs: false,
            last_synced_at: None,
            is_syncing: false,
            can_sync_at: None,
        }
    }
}

/// The connection as the app shows it. `origin` is the website's address.
pub(crate) fn status_body(status: Option<Status>, days: i32, origin: &str) -> Value {
    let mut body = json!(status.unwrap_or_else(Status::not_connected));
    body["historyDays"] = json!(days);
    body["webUrl"] = json!(format!("{origin}/dashboard/integrations#spotify"));
    body
}
