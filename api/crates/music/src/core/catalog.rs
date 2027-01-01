//! What Spotify answers about songs, artists, albums and playlists, as the cache
//! keeps it.
use super::spotify::{Error, Result, text};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

pub(crate) fn is_id(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric())
}
pub(crate) fn id(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| is_id(s))
}
pub(super) fn image(v: &Value) -> Option<&str> {
    v["images"]
        .as_array()?
        .iter()
        .filter_map(|x| text(&x["url"]))
        .find(|s| s.starts_with("https://"))
}
pub(crate) fn items(v: &Value) -> Result<&Vec<Value>> {
    v["items"].as_array().ok_or(Error::Unavailable)
}
/// When something was played or added, in milliseconds.
pub(super) fn time(v: &Value) -> Option<i64> {
    let at = chrono::DateTime::parse_from_rfc3339(text(v)?).ok()?;
    Some(at.timestamp_millis())
}
/// Only a playlist counts as the place of a play.
fn source(uri: &str) -> Option<&str> {
    let parts: Vec<_> = uri.split(':').collect();
    let v = match parts.as_slice() {
        ["spotify", "playlist", v] => v,
        ["spotify", "user", user, "playlist", v] if !user.is_empty() => v,
        _ => return None,
    };
    is_id(v).then_some(*v)
}
fn description(s: &str) -> String {
    static TAG: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new("(?i)</?[a-z][^<>]*>").unwrap());
    TAG.replace_all(s, "")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The details from one or more answers, and the place of each in a list.
#[derive(Default)]
pub(crate) struct Catalog {
    details: BTreeMap<(&'static str, String), Value>,
    ranks: BTreeMap<(&'static str, &'static str, String), usize>,
}
impl Catalog {
    fn add(&mut self, kind: &'static str, v: &Value, mut d: Value) -> Result<()> {
        let key = (kind, id(&v["id"]).ok_or(Error::Unavailable)?.to_owned());
        d["name"] = json!(v["name"].as_str().ok_or(Error::Unavailable)?);
        if let Some(img) = image(v).or_else(|| text(&self.details.get(&key)?["image"])) {
            d["image"] = json!(img)
        }
        self.details.insert(key, d);
        Ok(())
    }
    pub(crate) fn track(&mut self, v: &Value) -> Result<()> {
        let artists = v["artists"].as_array().ok_or(Error::Unavailable)?;
        let ids: Vec<_> = artists.iter().map(|a| &a["id"]).collect();
        self.add("album", &v["album"], json!({}))?;
        for a in artists {
            self.add("artist", a, json!({}))?
        }
        self.add(
            "track",
            v,
            json!({"albumId":v["album"]["id"],"artistIds":ids}),
        )
    }
    pub(crate) fn has_track(&self, id: &str) -> bool {
        self.details.contains_key(&("track", id.to_owned()))
    }
    fn rank(
        &mut self,
        list: &'static str,
        range: &'static str,
        v: &Value,
        position: usize,
    ) -> Result<()> {
        let id = id(&v["id"]).ok_or(Error::Unavailable)?.to_owned();
        self.ranks.entry((list, range, id)).or_insert(position);
        Ok(())
    }
    /// The songs or artists that somebody plays most.
    pub(crate) fn top(
        &mut self,
        list: &'static str,
        range: &'static str,
        page: &Value,
    ) -> Result<()> {
        for (position, v) in items(page)?.iter().enumerate() {
            if v["id"].is_null() {
                continue;
            }
            if list == "track" {
                self.track(v)?
            } else {
                self.add("artist", v, json!({}))?
            }
            self.rank(list, range, v, position)?;
        }
        Ok(())
    }
    /// Adds a page of somebody's playlists to `found`. Returns whether there is another.
    pub(crate) fn playlists(
        &mut self,
        page: &Value,
        offset: usize,
        found: &mut Vec<Value>,
    ) -> Result<bool> {
        let rows = items(page)?;
        for (i, v) in rows.iter().enumerate() {
            if v["id"].is_null() {
                continue;
            }
            let mut d = json!({});
            let total = v["items"]["total"].as_u64();
            if let Some(n) = total.or_else(|| v["tracks"]["total"].as_u64()) {
                d["count"] = json!(n)
            }
            let words = text(&v["description"]).map(description);
            if let Some(s) = words.filter(|s| !s.is_empty()) {
                d["description"] = json!(s)
            }
            self.add("playlist", v, d)?;
            self.rank("playlist", "all", v, i + offset)?;
            found.push(v.clone());
        }
        Ok(!rows.is_empty() && text(&page["next"]).is_some())
    }
    /// Every place in a list, as the database takes it.
    pub(crate) fn places(&self) -> Vec<Value> {
        self.ranks
            .iter()
            .map(|((k, range, id), pos)| json!({"list":k,"range":range,"id":id,"position":pos}))
            .collect()
    }
    /// The details as the database takes them. `seal` encrypts a text.
    pub(crate) fn seal(
        &self,
        seal: impl Fn(&str) -> Option<(String, String)>,
    ) -> Result<Vec<Value>> {
        self.details
            .iter()
            .map(|((kind, id), v)| {
                let (enc, iv) = seal(&v.to_string()).ok_or(Error::Unavailable)?;
                Ok(json!({"id":id,"kind":kind,"enc":enc,"iv":iv}))
            })
            .collect()
    }
}

/// The plays after `since`, from one page after another.
pub(crate) struct Plays {
    since: i64,
    /// The newest play that is known.
    pub latest: i64,
    pub catalog: Catalog,
    found: BTreeMap<(i64, String), Value>,
}
impl Plays {
    pub(crate) fn new(since: i64, latest: i64) -> Self {
        Self {
            since,
            latest,
            catalog: Catalog::default(),
            found: BTreeMap::new(),
        }
    }
    /// Adds the page after the time `after`. Returns the time for the next one.
    pub(crate) fn add(&mut self, page: &Value, after: i64, now: i64) -> Result<Option<i64>> {
        let rows = items(page)?;
        for row in rows {
            let at = time(&row["played_at"]).ok_or(Error::Unavailable)?;
            let track = &row["track"];
            if at <= self.since || at > now || track["id"].is_null() {
                continue;
            }
            self.catalog.track(track)?;
            let id = track["id"].as_str().unwrap().to_owned();
            let source = text(&row["context"]["uri"]).and_then(source);
            let play = json!({"at":at,"id":id,"source":source});
            self.found.insert((at, id), play);
            self.latest = self.latest.max(at);
        }
        let next = text(&page["next"]).and_then(|s| url::Url::parse(s).ok());
        let next = next.and_then(|url| {
            let (_, after) = url.query_pairs().find(|(k, _)| k == "after")?;
            after.parse::<i64>().ok()
        });
        Ok(next.filter(|n| !rows.is_empty() && *n > after && *n <= self.latest))
    }
    pub(crate) fn rows(&self) -> Vec<&Value> {
        self.found.values().collect()
    }
}

/// The playlists without those that came twice.
pub(crate) fn once(mut playlists: Vec<Value>) -> (Vec<Value>, BTreeSet<String>) {
    let mut seen = BTreeSet::new();
    playlists.retain(|row| id(&row["id"]).is_some_and(|id| seen.insert(id.to_owned())));
    (playlists, seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Value {
        json!({"id":id,"name":"Song","album":{"id":"Album","name":"Album"},"artists":[
            {"id":"Band","name":"Band","images":[{"url":"http://plain"},{"url":"https://band"}]}]})
    }
    fn played(song: Value, at: i64) -> Value {
        let at = chrono::DateTime::from_timestamp_millis(at).unwrap();
        json!({"track":song,"played_at":at.to_rfc3339()})
    }

    #[test]
    fn only_playlist_context_is_attributed() {
        assert_eq!(source("spotify:user:old:playlist:abc3"), Some("abc3"));
        assert_eq!(source("spotify:playlist:abc3"), Some("abc3"));
        assert_eq!(source("spotify:album:abc3"), None);
        assert_eq!(source("spotify:playlist:abc3?unsafe"), None);
        assert_eq!(
            description("My <b>best</b> &amp;  brightest"),
            "My best & brightest"
        );
    }

    #[test]
    fn plays_end_at_the_known_ones_and_at_the_clock() {
        let mut plays = Plays::new(1000, 1000);
        let page = |next: &str| {
            json!({"next":format!("https://example.test/?limit=50&after={next}"),"items":[
                played(song("Now"), 3000), played(song("Later"), 3001), played(song("Known"), 1000),
                played(json!({"id":null}), 2000)]})
        };
        assert_eq!(plays.add(&page("2000"), 1000, 3000), Ok(Some(2000)));
        let rows = plays.rows();
        assert_eq!(rows, [&json!({"at":3000,"id":"Now","source":null})]);
        assert_eq!(plays.latest, 3000);
        // A next page that goes back, stays or leads past every play would never end.
        for next in ["1999", "2000", "3001", "soon"] {
            assert_eq!(plays.add(&page(next), 2000, 3000), Ok(None), "{next}");
        }
        let empty = json!({"items":[],"next":"https://example.test/?after=2500"});
        assert_eq!(plays.add(&empty, 2000, 3000), Ok(None));
        let wrong = json!({"items":[{"track":song("A"),"played_at":"today"}]});
        assert_eq!(plays.add(&wrong, 2000, 3000), Err(Error::Unavailable));
    }

    #[test]
    fn a_later_answer_without_a_picture_keeps_the_first() {
        let mut catalog = Catalog::default();
        catalog.track(&song("A")).unwrap();
        let band = json!({"items":[{"id":"Band","name":"The Band"},{"id":null}]});
        catalog.top("artist", "long_term", &band).unwrap();
        let kept = &catalog.details[&("artist", "Band".to_owned())];
        assert_eq!(*kept, json!({"name":"The Band","image":"https://band"}));
        let sealed = catalog.seal(|text| Some((text.to_uppercase(), "iv".into())));
        assert_eq!(sealed.unwrap().len(), 3);
        assert_eq!(catalog.seal(|_| None), Err(Error::Unavailable));
    }

    #[test]
    fn a_playlist_counts_once_at_its_first_place() {
        let list = |id: &str| json!({"id":id,"name":"List"});
        let (mut catalog, mut found) = (Catalog::default(), vec![]);
        let page = json!({"items":[{"id":null},list("A")],"next":"more"});
        assert_eq!(catalog.playlists(&page, 0, &mut found), Ok(true));
        let page = json!({"items":[list("B"),list("A")],"next":null});
        assert_eq!(catalog.playlists(&page, 50, &mut found), Ok(false));
        let place = |id: &str, position| json!({"list":"playlist","range":"all","id":id,"position":position});
        assert_eq!(catalog.places(), [place("A", 1), place("B", 50)]);
        let (found, ids) = once(found);
        assert_eq!(found, [list("A"), list("B")]);
        assert_eq!(ids.len(), 2);
    }
}
