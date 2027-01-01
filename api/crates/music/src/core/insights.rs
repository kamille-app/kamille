//! Songs that are on most playlists, and playlists of other people.
use super::{Sealed, details::Resources};
use kamille_shared::json::{Malformed, iso_millis};
use serde::Deserialize;
use serde_json::{Value, json};

/// A playlist of somebody else, and who that is.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Owner {
    name: String,
    image: Option<String>,
    owner_name: Option<String>,
    owner_id: Option<String>,
}
fn component(id: &str) -> String {
    let mut text = String::new();
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            text.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(text, "%{byte:02X}");
        }
    }
    text
}
/// A song on several of a person's own playlists.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Held {
    id: String,
    count: i64,
    playlists: Vec<String>,
    expires_at: i64,
}
/// The songs that are on most of a person's own playlists.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Owned {
    pub binding: Option<String>,
    pub own_playlists: i64,
    pub counted_playlists: i64,
    pub songs: Vec<Held>,
}
impl Owned {
    /// Every song and playlist in it.
    pub fn ids(&self) -> Vec<&str> {
        let ids = self.songs.iter();
        let ids = ids.flat_map(|song| [&song.id].into_iter().chain(&song.playlists));
        ids.map(String::as_str).collect()
    }
}

/// The first ten that still have all their details.
pub(crate) fn most_playlists(ranked: &[Held], assets: &Resources, now: i64) -> Vec<Value> {
    ranked.iter().filter_map(|held| {
        let song = assets.get("track", &held.id, now)?;
        let mut until = held.expires_at.min(song.item.expires_at);
        let mut lists = held.playlists.iter().filter_map(|id| {
            let list = assets.get("playlist", id, now)?.item;
            until = until.min(list.expires_at);
            Some((id, list.details.name))
        }).collect::<Vec<_>>();
        lists.sort_by_cached_key(|(_, name)| name.to_lowercase());
        if until <= now {
            return None;
        }
        let album = song.album?;
        Some(json!({"id":held.id,"name":song.item.details.name,"url":song.item.url,"image":album.details.image,
            "album":{"name":album.details.name,"url":album.url},
            "artists":song.artists.iter().map(|a|json!({"id":a.id,"name":a.details.name,"url":a.url})).collect::<Vec<_>>(),
            "playlistCount":held.count,"playlists":lists.iter().map(|(id,name)|json!({"id":id,"name":name})).collect::<Vec<_>>(),"expiresAt":until}))
    }).take(10).collect()
}

/// How many plays came from a playlist. Times are milliseconds.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Source {
    /// Nothing for the plays that came from no playlist.
    id: Option<String>,
    owner: Option<String>,
    owner_expires_at: Option<i64>,
    /// Who owns a playlist of somebody else.
    #[serde(flatten)]
    sealed: Option<Sealed>,
    plays: i64,
    songs: i64,
    first: i64,
    last: i64,
    listed: bool,
    expires_at: i64,
}

/// Where the plays came from. `open` reads the details of an owner.
pub(crate) fn others_playlists<E: From<Malformed>>(
    sources: &[Source],
    ttl: i64,
    now: i64,
    open: impl Fn(&Sealed) -> Result<Owner, E>,
) -> Result<Value, E> {
    let since = sources.iter().map(|source| source.first).min();
    let mut spotify = 0;
    let mut unknown = 0;
    let mut others = Vec::new();
    for source in sources {
        let Some(id) = &source.id else {
            continue;
        };
        match (source.owner.as_deref(), &source.sealed) {
            (Some("spotify"), _) => spotify += source.plays,
            (None | Some("unknown"), _) => unknown += source.plays,
            (Some("other"), Some(sealed)) if others.len() < 10 => {
                let owner = open(sealed)?;
                let oid = component(owner.owner_id.as_deref().unwrap_or_default());
                let until = source
                    .expires_at
                    .min(source.owner_expires_at.ok_or(Malformed)?)
                    .min(source.first + ttl);
                if until <= now {
                    continue;
                }
                others.push(json!({"id":id,"name":owner.name,"image":owner.image,"url":format!("https://open.spotify.com/playlist/{id}"),
                   "owner":{"name":owner.owner_name,"url":format!("https://open.spotify.com/user/{oid}")},"listed":source.listed,
                   "plays":source.plays,"songs":source.songs,"lastPlayedAt":iso_millis(source.last),"expiresAt":until}));
            }
            _ => {}
        }
    }
    Ok(
        json!({"since":since.and_then(iso_millis),"spotifyPlays":spotify,"unknownPlays":unknown,"playlists":others}),
    )
}
