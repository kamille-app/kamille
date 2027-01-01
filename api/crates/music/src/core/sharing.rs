//! What the feed may show, as the website and the app read it.
use serde_json::{Value, json};

pub(crate) fn feed_body(settings: Option<(bool, Option<bool>)>) -> Value {
    let (playlists, liked) = settings.unwrap_or_default();
    json!({
        "connected": settings.is_some(),
        "enabled": playlists,
        "likedSongs": {
            "enabled": liked.unwrap_or(playlists),
            "followsPlaylists": liked.is_none()
        }
    })
}

pub(crate) fn sharing_body(playlists: bool, liked: Option<bool>) -> Value {
    json!({
        "sharesPlaylists": playlists,
        "sharesLikedSongs": liked.unwrap_or(playlists),
        "likedSongsFollowPlaylists": liked.is_none(),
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
                let body = feed_body(Some((playlists, liked)));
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
                let body = sharing_body(playlists, liked);
                assert_eq!(body["sharesPlaylists"], playlists);
                assert_eq!(body["sharesLikedSongs"], liked.unwrap_or(playlists));
                assert_eq!(body["likedSongsFollowPlaylists"], liked.is_none());
            }
        }
    }
}
