//! Songs and artists as the app and the dashboard show them.
use super::{
    details::{Found, Item, Resources},
    time::iso,
};
use chrono::{DateTime, Utc};
use kamille_shared::json::iso_millis;
use serde::Deserialize;
use serde_json::{Value, json};

/// A play of a song. Its row may be shown until `until`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Play {
    pub at: DateTime<Utc>,
    pub track: String,
    pub until: DateTime<Utc>,
}
impl Play {
    /// The song with the time it has left here, if all of it may still be shown.
    /// No play is shown longer than `ttl` after it was.
    pub fn song(&self, assets: &Resources, ttl: i64, now: i64) -> Option<Found> {
        let end = self.until.timestamp_millis();
        let end = end.min(self.at.timestamp_millis() + ttl);
        assets.get("track", &self.track, now)?.until(end, now)
    }
    pub fn played_at(&self) -> String {
        iso(self.at)
    }
    /// Where the page after this play starts.
    pub fn cursor(&self) -> String {
        format!("{}_{}", iso(self.at), self.track)
    }
}

/// A place in one of Spotify's rankings, or of a playlist in the library.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Listed {
    pub kind: String,
    pub range: String,
    pub id: String,
    pub position: i64,
    expires_at: i64,
}
impl Listed {
    pub fn item(&self, assets: &Resources, now: i64) -> Option<Found> {
        let item = assets.get(&self.kind, &self.id, now)?;
        item.until(self.expires_at, now)
    }
}

fn link(item: &Item) -> Value {
    json!({"name":item.details.name,"spotifyUrl":item.url})
}
fn cover(song: &Found) -> Option<&str> {
    song.album.as_ref()?.details.image.as_deref()
}

// Build an allowlist. Cache rows also contain internal artist and album ids.
pub(crate) fn song(song: &Found) -> Value {
    json!({
        "title":song.item.details.name,"spotifyUrl":song.item.url,"imageUrl":cover(song),
        "album":song.album.as_ref().map(link), "artists":song.artists.iter().map(link).collect::<Vec<_>>(),
        "expiresAt":iso_millis(song.item.expires_at),
    })
}

pub(crate) fn range(period: &str) -> Option<&'static str> {
    match period {
        "four_weeks" => Some("short_term"),
        "six_months" => Some("medium_term"),
        "one_year" => Some("long_term"),
        _ => None,
    }
}

pub(crate) fn ranked(place: &Listed, found: &Found) -> Value {
    let item = &found.item;
    let mut value = if place.kind == "track" {
        song(found)
    } else {
        json!({"name":item.details.name,"spotifyUrl":item.url,"imageUrl":item.details.image,"expiresAt":iso_millis(item.expires_at)})
    };
    value["rank"] = json!(place.position + 1);
    value
}

fn image(address: Option<&str>) -> Option<String> {
    let url = url::Url::parse(address?).ok()?;
    (url.scheme() == "https").then(|| url.into())
}
pub(crate) fn dashboard_track(song: &Found) -> Value {
    let artists = song
        .artists
        .iter()
        .map(|artist| artist.details.name.trim())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let item = &song.item;
    json!({"id":item.id,"name":item.details.name,"url":item.url,"imageUrl":image(cover(song)),"artists":artists})
}
pub(crate) fn dashboard_artist(artist: &Item) -> Value {
    let details = &artist.details;
    json!({"id":artist.id,"url":artist.url,"name":details.name,"genre":details.genre(),"imageUrl":image(details.image.as_deref())})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::details::Details;

    fn item(id: &str, name: &str, image: Option<&str>) -> Item {
        Item {
            id: format!("hidden {id}"),
            url: id.into(),
            expires_at: 1000,
            details: Details {
                name: name.into(),
                image: image.map(str::to_owned),
                ..Default::default()
            },
        }
    }

    #[test]
    fn app_periods_and_rank_are_independent_of_cache_labels_and_expiry_gaps() {
        assert_eq!(range("one_year"), Some("long_term"));
        assert_eq!(range("six_months"), Some("medium_term"));
        assert_eq!(range("four_weeks"), Some("short_term"));
        assert_eq!(range("short_term"), None);
        let song = Found {
            item: item("song", "Title", None),
            album: Some(item("album", "Album", Some("art"))),
            artists: vec![item("artist", "Name", None)],
        };
        let place = Listed {
            kind: "track".into(),
            range: "short_term".into(),
            id: "hidden song".into(),
            position: 4,
            expires_at: 9000,
        };
        assert_eq!(
            ranked(&place, &song),
            json!({
                "rank":5,"title":"Title","spotifyUrl":"song","imageUrl":"art",
                "album":{"name":"Album","spotifyUrl":"album"},"artists":[{"name":"Name","spotifyUrl":"artist"}],
                "expiresAt":"1970-01-01T00:00:01.000Z",
            })
        );
    }

    #[test]
    fn a_play_ends_with_its_song_its_row_or_the_history() {
        let mut assets = Resources::default();
        let mut song = item("song", "Title", None);
        song.details.album_id = Some("hidden album".into());
        song.details.artist_ids = Some(vec![]);
        assets.insert("track", song);
        assets.insert("album", item("album", "Album", None));
        let time = |ms| DateTime::from_timestamp_millis(ms).unwrap();
        let end = |until, ttl| {
            let play = Play {
                at: time(100),
                track: "hidden song".into(),
                until: time(until),
            };
            let song = play.song(&assets, ttl, 500)?;
            Some(song.item.expires_at)
        };
        assert_eq!(end(2000, 2000), Some(1000));
        assert_eq!(end(900, 2000), Some(900));
        assert_eq!(end(2000, 700), Some(800));
        assert_eq!(end(500, 2000), None);
        assert_eq!(end(2000, 400), None);
    }
}
