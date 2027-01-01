//! The stored details of songs, albums, artists and playlists.
use super::time::{expiry, now};
use kamille_shared::json::rows;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

// Deserialize the allowlist instead of forwarding arbitrary cache documents.
#[derive(Deserialize, Serialize)]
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

#[derive(Default)]
pub(crate) struct Resources(HashMap<String, HashMap<String, Value>>);
impl Resources {
    pub fn insert(&mut self, kind: &str, id: &str, value: Value) {
        let items = self.0.entry(kind.to_owned()).or_default();
        items.insert(id.to_owned(), value);
    }
    fn find(&self, kind: &str, id: &str) -> Option<&Value> {
        self.0.get(kind)?.get(id).filter(|v| expiry(v) > now())
    }
    pub fn get(&self, kind: &str, id: &str) -> Option<Value> {
        let mut v = self.find(kind, id)?.clone();
        let mut end = expiry(&v);
        if let Some(album) = v["albumId"].as_str().and_then(|id| self.find("album", id)) {
            end = end.min(expiry(album));
            v["album"] = album.clone();
        } else if kind == "track" {
            return None;
        }
        let mut artists = Vec::new();
        if kind == "track" && !v["artistIds"].is_array() {
            return None;
        }
        for id in rows(&v["artistIds"]) {
            if let Some(artist) = self.find("artist", id.as_str()?) {
                end = end.min(expiry(artist));
                artists.push(artist);
            } else if kind == "track" {
                return None;
            }
        }
        v["artists"] = json!(artists);
        v["expiresAt"] = json!(end);
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lifecycle_and_projection() {
        let fields: Details =
            serde_json::from_value(json!({"name":"Test","secret":"never"})).unwrap();
        assert_eq!(
            serde_json::to_value(fields).unwrap(),
            json!({"name":"Test"})
        );
        let mut resources = Resources::default();
        let end = now() + 30_000;
        for (kind, id, value) in [
            (
                "track",
                "song",
                json!({"artistIds":["art"],"albumId":"alb","expiresAt":end}),
            ),
            ("album", "alb", json!({"name":"A","expiresAt":end-1000})),
            ("artist", "art", json!({"name":"B","expiresAt":end-2000})),
        ] {
            assert!(resources.get("track", "song").is_none());
            resources
                .0
                .entry(kind.into())
                .or_default()
                .insert(id.into(), value);
        }
        let song = resources.get("track", "song").unwrap();
        assert_eq!(song["expiresAt"], end - 2000);
        resources
            .0
            .get_mut("album")
            .unwrap()
            .get_mut("alb")
            .unwrap()["expiresAt"] = json!(0);
        assert!(resources.get("track", "song").is_none());
    }
}
