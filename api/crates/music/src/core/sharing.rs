//! What the feed may show, as the website and the app read it.
use serde_json::{Value, json};

/// Whether the feed shows playlists and liked songs. Liked songs follow the
/// playlists until they have a switch of their own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Switches {
    pub playlists: bool,
    pub liked: Option<bool>,
}
impl Switches {
    fn liked(self) -> bool {
        self.liked.unwrap_or(self.playlists)
    }
}

/// The state of a connection, and what it shares.
#[derive(Debug, PartialEq)]
pub(crate) struct Sharing {
    pub status: String,
    pub switches: Switches,
}

pub(crate) fn feed_body(connected: Option<Switches>) -> Value {
    let switches = connected.unwrap_or_default();
    json!({
        "connected": connected.is_some(),
        "enabled": switches.playlists,
        "likedSongs": {
            "enabled": switches.liked(),
            "followsPlaylists": switches.liked.is_none()
        }
    })
}

pub(crate) fn sharing_body(switches: Switches) -> Value {
    json!({
        "sharesPlaylists": switches.playlists,
        "sharesLikedSongs": switches.liked(),
        "likedSongsFollowPlaylists": switches.liked.is_none(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_account_and_inherited_or_explicit_song_switches() {
        assert_eq!(
            feed_body(None),
            json!({
                "connected": false, "enabled": false,
                "likedSongs": {"enabled": false, "followsPlaylists": true}
            })
        );
        for playlists in [false, true] {
            for liked in [None, Some(false), Some(true)] {
                let body = feed_body(Some(Switches { playlists, liked }));
                assert_eq!(body["connected"], true);
                assert_eq!(body["enabled"], playlists);
                assert_eq!(body["likedSongs"]["enabled"], liked.unwrap_or(playlists));
                assert_eq!(body["likedSongs"]["followsPlaylists"], liked.is_none());
            }
        }
    }

    #[test]
    fn only_an_unset_liked_songs_switch_inherits() {
        for playlists in [false, true] {
            for liked in [None, Some(false), Some(true)] {
                let body = sharing_body(Switches { playlists, liked });
                assert_eq!(body["sharesPlaylists"], playlists);
                assert_eq!(body["sharesLikedSongs"], liked.unwrap_or(playlists));
                assert_eq!(body["likedSongsFollowPlaylists"], liked.is_none());
            }
        }
    }
}
