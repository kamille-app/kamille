//! Playlists and what is in them, for the website and the app.
use super::{
    Sealed,
    details::{Details, Item, Resources},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use kamille_shared::json::iso_millis;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cmp::Reverse;

pub(crate) const LIKED: &str = "liked-songs";

/// How far a playlist is read. Times are milliseconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Progress {
    /// Until when the library lists it. Nothing for the liked songs.
    pub listed: Option<i64>,
    /// Until when what was read may be kept.
    pub read: Option<i64>,
    /// How many items it had on Spotify at the last read.
    pub count: Option<i64>,
    pub refused: bool,
    pub complete: bool,
    pub refreshing: bool,
    /// How many items are stored.
    pub stored: i64,
}
impl Progress {
    pub fn readable(&self) -> bool {
        self.complete || self.stored > 0
    }
    /// Whether more items are on their way.
    pub fn updating(&self) -> bool {
        self.refreshing || self.count.is_some_and(|count| count > self.stored)
    }
}

/// The liked songs as a playlist. Nobody stores their name or address. Without a
/// read, they may be shown for as long as one would be kept.
pub(crate) fn liked(read: Option<&Progress>, ttl: i64, now: i64) -> Item {
    Item {
        id: LIKED.into(),
        url: "https://open.spotify.com/collection/tracks".into(),
        expires_at: read.and_then(|read| read.read).unwrap_or(now + ttl),
        details: Details {
            name: "Liked Songs".into(),
            count: read.and_then(|read| read.count),
            ..Default::default()
        },
    }
}

/// What a playlist row can say about something that is not a song on Spotify.
#[derive(Deserialize, Default)]
pub(crate) struct Entry {
    name: Option<String>,
    album: Option<String>,
    artists: Option<Vec<String>>,
    image: Option<String>,
    show: Option<String>,
}

/// A stored row of a playlist. An episode or a file of one's own has its details
/// in the row itself.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Row {
    pub playlist: String,
    pub position: i64,
    pub kind: String,
    pub id: Option<String>,
    added_at: Option<i64>,
    expires_at: i64,
    #[serde(flatten)]
    sealed: Option<Sealed>,
}

#[derive(Serialize)]
pub(crate) struct Link {
    pub name: String,
    url: Option<String>,
}
impl Link {
    fn to(item: &Item) -> Self {
        Self {
            name: item.details.name.clone(),
            url: Some(item.url.clone()),
        }
    }
    pub fn named(name: String) -> Self {
        Self { name, url: None }
    }
}

/// What a playlist row shows. The website gets it in this form.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Track {
    pub position: i64,
    pub kind: String,
    pub added_at: Option<String>,
    pub show: Option<String>,
    pub album: Option<Link>,
    pub artists: Vec<Link>,
    pub image: Option<String>,
    pub url: Option<String>,
    pub name: Option<String>,
    pub expires_at: i64,
}
impl Track {
    pub fn named(&self) -> bool {
        self.name.as_ref().is_some_and(|name| !name.is_empty())
    }
}

/// `open` reads the details that are in the row itself.
pub(crate) fn view<E>(
    row: &Row,
    assets: &Resources,
    now: i64,
    open: impl Fn(&Sealed) -> Result<Entry, E>,
) -> Result<Track, E> {
    let mut track = Track {
        position: row.position,
        kind: row.kind.clone(),
        added_at: row.added_at.and_then(iso_millis),
        expires_at: row.expires_at,
        ..Default::default()
    };
    if row.kind == "track" {
        let song = row.id.as_ref().and_then(|id| assets.get("track", id, now));
        let Some(song) = song else {
            track.kind = "missing".into();
            return Ok(track);
        };
        track.expires_at = row.expires_at.min(song.item.expires_at);
        track.artists = song.artists.iter().map(Link::to).collect();
        track.album = song.album.as_ref().map(Link::to);
        track.image = song.album.and_then(|album| album.details.image);
        track.name = Some(song.item.details.name);
        track.url = Some(song.item.url);
        return Ok(track);
    }
    let details = row.sealed.as_ref().map(open).transpose()?;
    let details = details.unwrap_or_default();
    if row.kind == "episode"
        && let Some(id) = &row.id
    {
        track.url = Some(format!("https://open.spotify.com/episode/{id}"));
    }
    track.name = details.name;
    track.image = details.image;
    track.show = details.show;
    let artists = details.artists.into_iter().flatten();
    track.artists = artists.map(Link::named).collect();
    let album = details.album.filter(|name| !name.is_empty());
    track.album = album.map(Link::named);
    Ok(track)
}

pub(crate) const LIST: &str = "music-playlists";
pub(crate) const TRACKS: &str = "music-playlist";

pub(crate) fn encode(list: &str, offset: usize) -> String {
    URL_SAFE_NO_PAD.encode(json!([list, offset.to_string()]).to_string())
}
pub(crate) fn decode(list: &str, raw: &str) -> Option<usize> {
    let decoded = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [tag, text]: [String; 2] = serde_json::from_slice(&decoded).ok()?;
    let n = text.parse::<usize>().ok()?;
    (tag == list && (1..=9_007_199_254_740_991).contains(&n) && encode(list, n) == raw).then_some(n)
}

pub(crate) fn tracks_state(liked: bool, library: bool, read: &Progress) -> &'static str {
    if liked && (!library || read.refused) {
        "needs_reconnect"
    } else if read.refused {
        "refused"
    } else if read.readable() {
        "ready"
    } else {
        "not_read_yet"
    }
}

/// A playlist as the app shows it, while it may be shown.
pub(crate) fn playlist(
    item: &Item,
    read: &Progress,
    library: bool,
    detail: bool,
    now: i64,
) -> Option<Value> {
    let liked = item.id == LIKED;
    let state = tracks_state(liked, library, read);
    let count = item.details.count;
    let count = if liked && state != "ready" {
        None
    } else if liked && detail {
        count.or(Some(read.stored))
    } else {
        count
    };
    let end = if liked {
        item.expires_at
    } else {
        item.expires_at.min(read.listed?)
    };
    if end <= now {
        return None;
    }
    Some(json!({
        "id":item.id,"kind":if liked {"liked_songs"} else {"playlist"},
        "name":item.details.name,"spotifyUrl":item.url,"imageUrl":item.details.image,
        "trackCount":count,"tracksState":state,"expiresAt":iso_millis(end),
    }))
}

/// A playlist row as the app shows it.
pub(crate) fn track(track: &Track) -> Value {
    let kind = match track.kind.as_str() {
        "track" => "song",
        "episode" => "episode",
        "local" => "local_file",
        "missing" => "pending",
        _ => "unavailable",
    };
    let link = |link: &Link| json!({"name":link.name,"spotifyUrl":link.url});
    json!({
        "position":track.position,"kind":kind,"title":track.name,"spotifyUrl":track.url,"imageUrl":track.image,
        "album":track.album.as_ref().map(link),
        "artists":track.artists.iter().map(link).collect::<Vec<_>>(),
        "podcast":track.show,"addedAt":track.added_at,"expiresAt":iso_millis(track.expires_at),
    })
}

// A fixed-width ISO UTC timestamp orders like the instant it represents.
// Sort undated rows last and resolve ties by their position on Spotify.
pub(crate) fn recent_key(track: &Track) -> (Reverse<Option<String>>, i64) {
    (Reverse(track.added_at.clone()), track.position)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursors_are_canonical_and_bound_to_their_list() {
        let raw = encode(LIST, 1);
        assert_eq!(raw, "WyJtdXNpYy1wbGF5bGlzdHMiLCIxIl0");
        assert_eq!(decode(LIST, &raw), Some(1));
        assert_eq!(decode(TRACKS, &raw), None);
        for bad in [
            encode(LIST, 0),
            encode(LIST, 9_007_199_254_740_992),
            format!("{raw}="),
            URL_SAFE_NO_PAD.encode(r#"["music-playlists","01"]"#),
        ] {
            assert_eq!(decode(LIST, &bad), None);
        }
    }

    #[test]
    fn lost_library_access_hides_existing_likes_and_count() {
        let read = Progress {
            stored: 17,
            complete: true,
            ..Default::default()
        };
        let mut item = liked(None, 60_000, 0);
        item.details.count = Some(17);
        let hidden = playlist(&item, &read, false, true, 0).unwrap();
        assert_eq!(hidden["kind"], "liked_songs");
        assert_eq!(hidden["tracksState"], "needs_reconnect");
        assert!(hidden["trackCount"].is_null());
        assert!(playlist(&item, &read, true, true, 60_000).is_none());
        let refused = Progress {
            refused: true,
            stored: 17,
            ..Default::default()
        };
        assert_eq!(tracks_state(true, true, &refused), "needs_reconnect");
        assert_eq!(tracks_state(false, true, &refused), "refused");
        assert_eq!(tracks_state(true, true, &read), "ready");
        let unread = Progress::default();
        assert_eq!(tracks_state(false, true, &unread), "not_read_yet");
    }

    #[test]
    fn translates_provider_kinds_and_sorts_ties_by_position() {
        let assets = Resources::default();
        for (kind, expected) in [
            ("track", "pending"),
            ("episode", "episode"),
            ("local", "local_file"),
            ("unavailable", "unavailable"),
            ("new", "unavailable"),
        ] {
            let row = json!({"playlist":"list","position":1,"kind":kind,"id":"a","addedAt":null,"expiresAt":1000,"enc":"secret","iv":"iv"});
            let row: Row = serde_json::from_value(row).unwrap();
            let shown = view(&row, &assets, 0, |sealed| {
                assert_eq!((&*sealed.enc, &*sealed.iv), ("secret", "iv"));
                let show = Some("show".into());
                Ok::<_, ()>(Entry {
                    show,
                    ..Default::default()
                })
            });
            let shown = track(&shown.unwrap());
            assert_eq!(shown["kind"], expected);
            // A song has its details elsewhere.
            assert_eq!(shown["podcast"].is_null(), kind == "track");
            assert!(shown.get("enc").is_none());
        }
        let song = Track {
            kind: "track".into(),
            ..Default::default()
        };
        assert_eq!(track(&song)["kind"], "song");
        let mut rows = [
            (0, None),
            (1, Some("2026-01-01T00:00:00.000Z")),
            (3, Some("2026-02-01T00:00:00.000Z")),
            (2, Some("2026-02-01T00:00:00.000Z")),
        ]
        .map(|(position, at)| Track {
            position,
            added_at: at.map(str::to_owned),
            ..Default::default()
        });
        rows.sort_by_key(recent_key);
        assert_eq!(rows.map(|r| r.position), [2, 3, 1, 0]);
    }
}
