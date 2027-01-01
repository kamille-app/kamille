//! What the sync asks of Spotify. `outbound` asks the real one, and a test can bring
//! its own.
use serde_json::Value;

/// Why a sync could not go on. It never holds what Spotify answered, so that cannot
/// reach a log or the database.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    /// The database, the key or an answer cannot be used. A later run may work.
    Unavailable,
    /// The person has to connect again.
    Grant,
    /// 401 or 403.
    Denied(u16),
    /// Too many requests, and for how many seconds to wait.
    Rate(i64),
    /// The time of this run is over. The next one goes on from here.
    Stopped,
    Missing,
}
pub(crate) type Result<T> = std::result::Result<T, Error>;

/// What Spotify gives tokens for.
#[derive(Copy, Clone)]
pub(crate) enum Grant<'a> {
    Code(&'a str),
    Refresh(&'a str),
}

pub(crate) trait Spotify: Send + Sync {
    /// Exchange a code or a refresh token for new tokens.
    fn grant(&self, grant: Grant<'_>) -> impl Future<Output = Result<Value>> + Send;
    /// Read one path of the Web API.
    fn get(&self, access: &str, path: &str) -> impl Future<Output = Result<Value>> + Send;
}

/// A text that is not empty.
pub(crate) fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
