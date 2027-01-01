//! The stored details of songs, albums, artists and playlists.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// Deserialize the allowlist instead of forwarding arbitrary cache documents.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Details {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing)]
    pub genre: Option<String>,
    #[serde(skip_serializing)]
    pub genres: Option<Vec<String>>,
}
impl Details {
    /// The first genre of an artist that is not blank.
    pub fn genre(&self) -> Option<&str> {
        self.genre
            .iter()
            .chain(self.genres.iter().flatten())
            .map(|genre| genre.trim())
            .find(|genre| !genre.is_empty())
    }
}

/// A stored item, and until when it may be shown.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Item {
    pub id: String,
    pub url: String,
    pub expires_at: i64,
    #[serde(flatten)]
    pub details: Details,
}

/// An item with its album and artists. A song always has both. The time of the
/// item is that of whatever expires first.
#[derive(Serialize)]
pub(crate) struct Found {
    #[serde(flatten)]
    pub item: Item,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<Item>,
    pub artists: Vec<Item>,
}
impl Found {
    /// The same with less time left, or nothing if that time is over.
    pub fn until(mut self, end: i64, now: i64) -> Option<Self> {
        self.item.expires_at = self.item.expires_at.min(end);
        (self.item.expires_at > now).then_some(self)
    }
}

#[derive(Default)]
pub(crate) struct Resources(HashMap<String, HashMap<String, Item>>);
impl Resources {
    pub fn insert(&mut self, kind: &str, item: Item) {
        let items = self.0.entry(kind.to_owned()).or_default();
        items.insert(item.id.clone(), item);
    }
    fn find(&self, kind: &str, id: &str, now: i64) -> Option<&Item> {
        self.0.get(kind)?.get(id).filter(|i| i.expires_at > now)
    }
    /// An item that may be shown. A song without its album or one of its artists
    /// is left out.
    pub fn get(&self, kind: &str, id: &str, now: i64) -> Option<Found> {
        let mut item = self.find(kind, id, now)?.clone();
        let whole = kind == "track";
        let album = item.details.album_id.as_deref();
        let album = album.and_then(|id| self.find("album", id, now)).cloned();
        if whole && (album.is_none() || item.details.artist_ids.is_none()) {
            return None;
        }
        let mut artists = Vec::new();
        for id in item.details.artist_ids.iter().flatten() {
            match self.find("artist", id, now) {
                Some(artist) => artists.push(artist.clone()),
                None if whole => return None,
                None => {}
            }
        }
        let parts = album.iter().chain(&artists).map(|part| part.expires_at);
        item.expires_at = parts.fold(item.expires_at, i64::min);
        Some(Found {
            item,
            album,
            artists,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn lifecycle_and_projection() {
        let fields: Details =
            serde_json::from_value(json!({"name":"Test","secret":"never"})).unwrap();
        assert_eq!(
            serde_json::to_value(fields).unwrap(),
            json!({"name":"Test"})
        );
        let mut resources = Resources::default();
        let (now, end) = (1_000_000, 1_030_000);
        for (kind, id, expires_at, details) in [
            (
                "track",
                "song",
                end,
                json!({"name":"S","artistIds":["art"],"albumId":"alb"}),
            ),
            ("album", "alb", end - 1000, json!({"name":"A"})),
            ("artist", "art", end - 2000, json!({"name":"B"})),
        ] {
            assert!(resources.get("track", "song", now).is_none());
            let item = Item {
                id: id.into(),
                url: id.to_uppercase(),
                expires_at,
                details: serde_json::from_value(details).unwrap(),
            };
            resources.insert(kind, item);
        }
        let song = resources.get("track", "song", now).unwrap();
        // The website gets songs in this form.
        assert_eq!(
            json!(song),
            json!({
                "id":"song","url":"SONG","name":"S","albumId":"alb","artistIds":["art"],"expiresAt":end-2000,
                "album":{"id":"alb","url":"ALB","name":"A","expiresAt":end-1000},
                "artists":[{"id":"art","url":"ART","name":"B","expiresAt":end-2000}],
            })
        );
        assert!(song.until(now, now).is_none());
        let album = resources.0.get_mut("album").unwrap();
        album.get_mut("alb").unwrap().expires_at = now;
        assert!(resources.get("track", "song", now).is_none());
    }

    #[test]
    fn a_genre_is_the_first_that_is_not_blank() {
        let genre = |details| {
            let details: Details = serde_json::from_value(details).unwrap();
            details.genre().map(str::to_owned)
        };
        let all = json!({"name":"","genre":" indie ","genres":["rock"]});
        assert_eq!(genre(all).as_deref(), Some("indie"));
        let blank = json!({"name":"","genre":" ","genres":["","rock"]});
        assert_eq!(genre(blank).as_deref(), Some("rock"));
        assert_eq!(genre(json!({"name":"","genres":[]})), None);
    }
}
