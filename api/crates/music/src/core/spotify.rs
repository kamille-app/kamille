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
    /// Spotify refused one kind of request for so many seconds, for all accounts together.
    /// Kamille cannot know which other kinds are affected, so it asks nothing until then.
    Quota(i64),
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

/// The most that one answer has of anything but the entries of a playlist.
pub(crate) const PAGE: usize = 50;
/// What the jobs read of an account. `outbound` knows where it is.
#[derive(Copy, Clone, Debug)]
pub(crate) enum Ask<'a> {
    Me,
    /// Plays after this time, in milliseconds.
    Plays {
        after: i64,
    },
    /// What somebody plays most, of `track` or `artist`.
    Top {
        kind: &'static str,
        range: &'static str,
    },
    Playlists {
        offset: usize,
    },
    /// The name and the owner of a playlist.
    Playlist(&'a str),
    Entries {
        playlist: &'a str,
        offset: usize,
    },
    Liked {
        offset: usize,
    },
    /// The details of at most `PAGE` songs.
    Tracks(&'a [&'a str]),
}

pub(crate) trait Spotify: Send + Sync {
    /// Exchange a code or a refresh token for new tokens.
    fn grant(&self, grant: Grant<'_>) -> impl Future<Output = Result<Value>> + Send;
    /// Read something with somebody's access token.
    fn get(&self, access: &str, ask: Ask<'_>) -> impl Future<Output = Result<Value>> + Send;
}

/// A text that is not empty.
pub(crate) fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
