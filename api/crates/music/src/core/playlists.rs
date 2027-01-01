//! Playlists and what is in them, for the website and the app.
use super::{
    details::Resources,
    listening::link,
    time::{expiry, now},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use kamille_shared::json::{iso_millis, rows};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cmp::Reverse;

pub(crate) const LIKED: &str = "liked-songs";

/// The liked songs as a playlist. Nobody stores their name or address.
pub(crate) fn liked(read: &Value, ttl: i64) -> Value {
    let mut item = json!({"id":LIKED,"name":"Liked Songs","url":"https://open.spotify.com/collection/tracks","image":null,
        "expiresAt":read["read"].as_i64().unwrap_or_else(||now()+ttl)});
    if !read["count"].is_null() {
        item["count"] = read["count"].clone()
    }
    item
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
/// A stored row of a playlist. `open` reads the details that an episode or a file
/// of one's own has in the row itself.
pub(crate) fn view<E>(
    assets: &Resources,
    row: &Value,
    open: impl Fn(&Value) -> Result<Entry, E>,
) -> Result<Value, E> {
    let mut v = json!({"position":row["position"],"kind":row["kind"],"addedAt":row["addedAt"].as_i64().and_then(iso_millis),
        "show":null,"album":null,"artists":[],"image":null,"url":null,"name":null,"expiresAt":row["expiresAt"]});
    if row["kind"] == "track" {
        if let Some(song) = row["id"].as_str().and_then(|id| assets.get("track", id)) {
            v["name"] = song["name"].clone();
            v["url"] = song["url"].clone();
            v["image"] = song["album"]["image"].clone();
            v["artists"] = json!(
                rows(&song["artists"])
                    .iter()
                    .map(|a| json!({"name":a["name"],"url":a["url"]}))
                    .collect::<Vec<_>>()
            );
            v["album"] = json!({"name":song["album"]["name"],"url":song["album"]["url"]});
            v["expiresAt"] = json!(expiry(row).min(expiry(&song)));
        } else {
            v["kind"] = json!("missing");
        }
    } else {
        let details: Entry = if row["enc"].is_string() && row["iv"].is_string() {
            open(row)?
        } else {
            Entry::default()
        };
        if row["kind"] == "episode"
            && let Some(id) = row["id"].as_str()
        {
            v["url"] = json!(format!("https://open.spotify.com/episode/{id}"));
        }
        v["name"] = json!(details.name);
        v["image"] = json!(details.image);
        v["show"] = json!(details.show);
        v["artists"] = json!(
            details
                .artists
                .unwrap_or_default()
                .iter()
                .map(|name| json!({"name":name,"url":null}))
                .collect::<Vec<_>>()
        );
        if let Some(album) = details.album.filter(|s| !s.is_empty()) {
            v["album"] = json!({"name":album,"url":null})
        }
    }
    Ok(v)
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

pub(crate) fn tracks_state(liked: bool, library: bool, read: &Value) -> &'static str {
    if liked && (!library || read["refused"] == true) {
        "needs_reconnect"
    } else if read["refused"] == true {
        "refused"
    } else if read["complete"] == true || read["stored"].as_i64().unwrap_or(0) > 0 {
        "ready"
    } else {
        "not_read_yet"
    }
}

pub(crate) fn playlist(item: &Value, read: &Value, library: bool, detail: bool) -> Option<Value> {
    let liked = item["id"] == LIKED;
    let state = tracks_state(liked, library, read);
    let count = if liked && state != "ready" {
        &Value::Null
    } else if liked && detail && item["count"].is_null() {
        &read["stored"]
    } else {
        &item["count"]
    };
    let end = if liked {
        expiry(item)
    } else {
        expiry(item).min(read["listed"].as_i64()?)
    };
    if end <= now() {
        return None;
    }
    Some(json!({
        "id":item["id"],"kind":if liked {"liked_songs"} else {"playlist"},
        "name":item["name"],"spotifyUrl":item["url"],"imageUrl":item["image"],
        "trackCount":count,"tracksState":state,"expiresAt":iso_millis(end),
    }))
}

pub(crate) fn track(item: &Value) -> Value {
    let kind = match item["kind"].as_str() {
        Some("track") => "song",
        Some("episode") => "episode",
        Some("local") => "local_file",
        Some("missing") => "pending",
        _ => "unavailable",
    };
    json!({
        "position":item["position"],"kind":kind,"title":item["name"],"spotifyUrl":item["url"],"imageUrl":item["image"],
        "album":(!item["album"].is_null()).then(||link(&item["album"])),
        "artists":rows(&item["artists"]).iter().map(link).collect::<Vec<_>>(),
        "podcast":item["show"],"addedAt":item["addedAt"],"expiresAt":iso_millis(expiry(item)),
    })
}

// A fixed-width ISO UTC timestamp orders like the instant it represents.
// Sort undated rows last and resolve ties by their position on Spotify.
pub(crate) fn recent_key(row: &Value) -> (Reverse<Option<String>>, i64) {
    (
        Reverse(row["addedAt"].as_str().map(str::to_owned)),
        row["position"].as_i64().unwrap_or_default(),
    )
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
        let item = json!({"id":LIKED,"count":17,"expiresAt":now()+60000});
        let read = json!({"stored":17,"complete":true});
        let hidden = playlist(&item, &read, false, true).unwrap();
        assert_eq!(hidden["kind"], "liked_songs");
        assert_eq!(hidden["tracksState"], "needs_reconnect");
        assert!(hidden["trackCount"].is_null());
        let refused = json!({"refused":true,"stored":17});
        assert_eq!(tracks_state(true, true, &refused), "needs_reconnect");
        assert_eq!(tracks_state(false, true, &refused), "refused");
        assert_eq!(tracks_state(true, true, &read), "ready");
        assert_eq!(tracks_state(false, true, &json!({})), "not_read_yet");
    }

    #[test]
    fn translates_provider_kinds_and_sorts_ties_by_position() {
        for (kind, expected) in [
            ("track", "song"),
            ("episode", "episode"),
            ("local", "local_file"),
            ("unavailable", "unavailable"),
            ("missing", "pending"),
        ] {
            let row = track(&json!({"kind":kind,"show":"show","enc":"secret","expiresAt":1000}));
            assert_eq!(row["kind"], expected);
            assert_eq!(row["podcast"], "show");
            assert!(row.get("enc").is_none());
        }
        let mut rows = [
            json!({"position":0,"addedAt":null}),
            json!({"position":1,"addedAt":"2026-01-01T00:00:00.000Z"}),
            json!({"position":3,"addedAt":"2026-02-01T00:00:00.000Z"}),
            json!({"position":2,"addedAt":"2026-02-01T00:00:00.000Z"}),
        ];
        rows.sort_by_key(recent_key);
        assert_eq!(rows.map(|r| r["position"].as_i64().unwrap()), [2, 3, 1, 0]);
    }
}
