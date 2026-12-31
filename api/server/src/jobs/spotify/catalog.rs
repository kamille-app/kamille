use super::*;
use std::collections::BTreeMap;
use std::sync::LazyLock;
pub(super) fn id(v: &Value) -> Option<&str> {
    text(v).filter(|s| s.bytes().all(|b| b.is_ascii_alphanumeric()))
}
pub(super) fn image(v: &Value) -> Option<&str> {
    v["images"]
        .as_array()?
        .iter()
        .filter_map(|x| text(&x["url"]))
        .find(|s| s.starts_with("https://"))
}
pub(super) fn items(v: &Value) -> Result<&Vec<Value>> {
    v["items"].as_array().ok_or(Error::Unavailable)
}
fn source(uri: &str) -> Option<&str> {
    let parts: Vec<_> = uri.split(':').collect();
    let v = match parts.as_slice() {
        ["spotify", "playlist", v] => v,
        ["spotify", "user", user, "playlist", v] if !user.is_empty() => v,
        _ => return None,
    };
    (!v.is_empty() && v.bytes().all(|c| c.is_ascii_alphanumeric())).then_some(*v)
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
#[derive(Default)]
pub(super) struct Catalog {
    details: BTreeMap<(&'static str, String), Value>,
    ranks: BTreeMap<(&'static str, &'static str, String), usize>,
}
impl Catalog {
    pub(super) fn add(&mut self, kind: &'static str, v: &Value, mut d: Value) -> Result<()> {
        let key = (kind, id(&v["id"]).ok_or(Error::Unavailable)?.to_owned());
        d["name"] = json!(v["name"].as_str().ok_or(Error::Unavailable)?);
        if let Some(img) = image(v).or_else(|| text(&self.details.get(&key)?["image"])) {
            d["image"] = json!(img)
        }
        self.details.insert(key, d);
        Ok(())
    }
    pub(super) fn track(&mut self, v: &Value) -> Result<()> {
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
    pub(super) fn seal(&self, key: &Key) -> Result<Vec<Value>> {
        self.details
            .iter()
            .map(|((kind, id), v)| {
                let (enc, iv) = key.seal(&v.to_string()).ok_or(Error::Unavailable)?;
                Ok(json!({"id":id,"kind":kind,"enc":enc,"iv":iv}))
            })
            .collect()
    }
    fn rank(
        &mut self,
        list: &'static str,
        range: &'static str,
        v: &Value,
        pos: usize,
    ) -> Result<()> {
        self.ranks
            .entry((
                list,
                range,
                id(&v["id"]).ok_or(Error::Unavailable)?.to_owned(),
            ))
            .or_insert(pos);
        Ok(())
    }
}
impl Run<'_> {
    pub(super) async fn plays(&mut self) -> Result<()> {
        let mut catalog = Catalog::default();
        let mut plays = BTreeMap::new();
        let mut latest = self.cursor["after"].as_i64().unwrap_or(0);
        let since = (now() - i64::from(self.days) * 86_400_000).max(
            if insights() && self.grant["sources"] == true {
                0
            } else {
                latest
            },
        );
        let mut after = since;
        for _ in 0..20 {
            let page = self
                .get(&format!("me/player/recently-played?limit=50&after={after}"))
                .await?;
            let rows = items(&page)?;
            for row in rows {
                let at = text(&row["played_at"])
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .ok_or(Error::Unavailable)?
                    .timestamp_millis();
                let track = &row["track"];
                if at <= since || at > now() || track["id"].is_null() {
                    continue;
                }
                catalog.track(track)?;
                let key = track["id"].as_str().unwrap().to_owned();
                plays.insert((at,key.clone()),json!({"at":at,"id":key,"source":text(&row["context"]["uri"]).and_then(source)}));
                latest = latest.max(at);
            }
            let Some(next) = text(&page["next"])
                .and_then(|s| reqwest::Url::parse(s).ok())
                .and_then(|u| {
                    u.query_pairs()
                        .find(|(k, _)| k == "after")?
                        .1
                        .parse::<i64>()
                        .ok()
                })
                .filter(|n| !rows.is_empty() && *n > after && *n <= latest)
            else {
                break;
            };
            after = next;
        }
        let mut cursor = self.cursor.clone();
        cursor["after"] = json!(latest);
        let added=self.step("plays",json!({"insights":insights(),"plays":plays.values().collect::<Vec<_>>(),"items":catalog.seal(&self.api.key)?,"cursor":cursor})).await?.as_u64().ok_or(Error::Unavailable)?;
        self.cursor = cursor;
        self.changes.push(json!({"kind":"play","added":added}));
        self.skipped = (plays.len() as u64).saturating_sub(added);
        Ok(())
    }
    pub(super) async fn playlist_list(&mut self, c: &mut Catalog) -> Result<Vec<Value>> {
        let mut result = vec![];
        for offset in (0..=100_000).step_by(50) {
            let page = self
                .get(&format!("me/playlists?limit=50&offset={offset}"))
                .await?;
            let rows = items(&page)?;
            for (i, v) in rows.iter().enumerate() {
                if v["id"].is_null() {
                    continue;
                }
                let mut d = json!({});
                if let Some(n) = v["items"]["total"]
                    .as_u64()
                    .or_else(|| v["tracks"]["total"].as_u64())
                {
                    d["count"] = json!(n)
                }
                if let Some(s) = text(&v["description"])
                    .map(description)
                    .filter(|s| !s.is_empty())
                {
                    d["description"] = json!(s)
                }
                c.add("playlist", v, d)?;
                c.rank("playlist", "all", v, i + offset)?;
                result.push(v.clone());
            }
            if rows.is_empty() || text(&page["next"]).is_none() {
                return Ok(result);
            }
        }
        Err(Error::Unavailable)
    }
    pub(super) async fn lists(&mut self) -> Result<Vec<Value>> {
        let mut c = Catalog::default();
        for range in ["short_term", "medium_term", "long_term"] {
            for k in ["track", "artist"] {
                let page = self
                    .get(&format!("me/top/{k}s?limit=50&time_range={range}"))
                    .await?;
                for (i, v) in items(&page)?.iter().enumerate() {
                    if v["id"].is_null() {
                        continue;
                    }
                    if k == "track" {
                        c.track(v)?
                    } else {
                        c.add("artist", v, json!({}))?
                    }
                    c.rank(k, range, v, i)?;
                }
            }
        }
        let list = self.playlist_list(&mut c).await?;
        let entries = c
            .ranks
            .iter()
            .map(|((k, range, id), pos)| json!({"list":k,"range":range,"id":id,"position":pos}))
            .collect::<Vec<_>>();
        let changes = self
            .step(
                "lists",
                json!({"items":c.seal(&self.api.key)?,"entries":entries}),
            )
            .await?;
        self.changes.extend(
            changes
                .as_array()
                .ok_or(Error::Unavailable)?
                .iter()
                .cloned(),
        );
        Ok(list)
    }
    pub(super) async fn refill(&mut self) -> Result<()> {
        let mut unavailable = self.cursor["unavailable"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let skip = unavailable
            .iter()
            .filter_map(|v| id(&v["id"]))
            .collect::<Vec<_>>();
        let missing = self.step("missing", json!({"skip":skip})).await?;
        let ids = missing
            .as_array()
            .ok_or(Error::Unavailable)?
            .iter()
            .filter_map(id)
            .collect::<Vec<_>>();
        for chunk in ids.chunks(50) {
            let mut c = Catalog::default();
            let page = match self.get(&format!("tracks?ids={}", chunk.join(","))).await {
                Err(Error::Missing | Error::Denied(403)) => break,
                v => v?,
            };
            for v in page["tracks"].as_array().ok_or(Error::Unavailable)? {
                if !v["id"].is_null() {
                    c.track(v)?
                }
            }
            for &key in chunk {
                if !c.details.contains_key(&("track", key.to_owned())) {
                    unavailable.push(json!({"id":key,"checkedAt":now()}))
                }
            }
            unavailable.drain(..unavailable.len().saturating_sub(1000));
            self.cursor["unavailable"] = json!(unavailable);
            self.step(
                "catalog",
                json!({"items":c.seal(&self.api.key)?,"cursor":self.cursor}),
            )
            .await?;
        }
        Ok(())
    }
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
