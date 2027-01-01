use super::*;
use sha2::{Digest, Sha256};

fn outdoors(v: &Value) -> bool {
    v["manual"] != true
        && v["trainer"] != true
        && (["polyline", "summary_polyline"]
            .iter()
            .any(|k| text(&v["map"][*k]).is_some_and(|s| !s.trim().is_empty()))
            || ["start_latlng", "end_latlng"]
                .iter()
                .any(|k| v[*k].as_array().is_some_and(|a| a.len() == 2)))
}
fn streams(v: &Value) -> Option<Value> {
    let mut result = json!({});
    for name in ["altitude", "distance"] {
        let val = if let Some(items) = v.as_array() {
            items
                .iter()
                .find(|e| e["type"] == name)
                .unwrap_or(&Value::Null)
        } else {
            &v[name]
        };
        if val["data"]
            .as_array()
            .is_some_and(|a| a.len() >= 2 && a.iter().all(Value::is_number))
        {
            result[name] = val.clone();
            result[name]["type"] = json!(name)
        }
    }
    result.get("altitude").map(|_| result.clone())
}
fn photo_key(v: &Value) -> Option<String> {
    if let Some(n) = v["id"].as_u64().filter(|n| *n > 0) {
        return Some(n.to_string());
    }
    if let Some(id) = text(&v["id"])
        .filter(|s| s.len() <= 19 && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some(id.into());
    }
    let s = text(&v["unique_id"])?.trim();
    (s.len() <= 128
        && s.as_bytes().first()?.is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
    .then(|| s.to_string())
}
fn photo_url(v: &Value) -> Option<&str> {
    v["urls"]
        .as_object()?
        .iter()
        .filter_map(|(k, val)| {
            let url = text(val)?.trim();
            url.starts_with("https://")
                .then(|| (k.parse::<u32>().unwrap_or(0), url))
        })
        .max_by_key(|p| p.0)
        .map(|(_, u)| u)
}
fn athlete(v: &Value) -> String {
    if let Some(n) = v["id"].as_u64().filter(|n| *n > 0) {
        return n.to_string();
    }
    let digest = format!("{:x}", Sha256::digest(v.to_string()));
    let first = text(&v["firstname"]).unwrap_or("").trim();
    let last = text(&v["lastname"]).unwrap_or("").trim();
    let label = if first.is_empty() && last.is_empty() {
        v["resource_state"].as_i64().unwrap_or(0).to_string()
    } else {
        format!("{first}:{last}")
    };
    format!("synthetic:{label}:{}", &digest[..16])
}
impl<S: Covers> Run<'_, S> {
    async fn photo(&self, id: &str, p: &Value, index: usize) -> Result<bool> {
        let key = photo_key(p).ok_or(Error::Failed)?;
        let mut d = json!({"id":id,"photo":key,"position":index});
        if self.step("photo_check", d.clone()).await?["stored"] == true {
            return Ok(false);
        }
        let url = photo_url(p).ok_or(Error::Failed)?;
        let (meta, bytes) = self.store.cover(url).await.ok_or(Error::Failed)?;
        let mime = text(&meta["mime"]).ok_or(Error::Failed)?;
        d["url"] = json!(url);
        d["meta"] = meta.clone();
        let r = self.step("photo_reserve", d.clone()).await?;
        if r["stored"] == true {
            return Ok(false);
        }
        d["token"] = r["token"].clone();
        d["variants"] = self
            .store
            .upload_cover(text(&r["key"]).ok_or(Error::Failed)?, mime, bytes)
            .await
            .ok_or(Error::Failed)?;
        Ok(self.step("photo_save", d).await?["imported"] == true)
    }
    pub(super) async fn detail(
        &mut self,
        id: &str,
        known: &Value,
        refresh: bool,
    ) -> Result<(bool, u64, u64)> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Failed);
        }
        let path = format!("activities/{id}");
        let mut w = self.get(&path).await?;
        if w["id"].as_u64().is_none_or(|n| n.to_string() != id) {
            return Err(Error::Failed);
        }
        let mut complete = true;
        if outdoors(&w) && (refresh || streams(&known["streams"]).is_none()) {
            match self
                .get(&format!(
                    "{path}/streams?keys=altitude,distance&key_by_type=true"
                ))
                .await
            {
                Ok(value) => {
                    if let Some(set) = streams(&value) {
                        w["streams"] = set
                    }
                }
                Err(Error::Refused) => (),
                Err(Error::Rate) if !refresh => return Err(Error::Rate),
                Err(_) => complete = false,
            }
        }
        self.step("detail", json!({"id":id,"detail":w})).await?;
        let count = |k: &str| w[k].as_u64().unwrap_or(0);
        let expected = count("total_photo_count").max(count("photo_count"));
        let mut imported = 0;
        let mut failed = 0;
        if expected > 0 {
            match self.get(&format!("{path}/photos?size=2048")).await {
                Ok(Value::Array(photos)) => {
                    failed = expected.saturating_sub(photos.len() as u64);
                    let mut names = vec![];
                    for (i, p) in photos.iter().enumerate() {
                        if let Some(key) = photo_key(p) {
                            names.push(format!("strava-{id}-{key}.jpg"));
                        }
                        match self.photo(id, p, i).await {
                            Ok(added) => imported += u64::from(added),
                            Err(Error::Stale) => return Err(Error::Stale),
                            Err(_) => failed += 1,
                        }
                    }
                    if refresh && failed == 0 && !names.is_empty() {
                        self.step("gallery", json!({"photos":names})).await?;
                    }
                }
                Err(Error::Rate) if !refresh => return Err(Error::Rate),
                _ => failed = expected,
            }
        }
        for (op, n) in [("comments", "comment_count"), ("kudos", "kudos_count")] {
            if count(n) == 0 && !refresh {
                continue;
            }
            let data = if count(n) == 0 {
                vec![]
            } else {
                match self.get(&format!("{path}/{op}")).await {
                    Ok(Value::Array(items)) => items,
                    Err(Error::Rate) if !refresh => return Err(Error::Rate),
                    _ => {
                        complete = false;
                        continue;
                    }
                }
            };
            let items = if op == "comments" {
                if data.iter().any(|c| {
                    !c["id"].is_number()
                        || !c["text"].is_string()
                        || c["activity_id"]
                            .as_u64()
                            .is_some_and(|v| v.to_string() != id)
                }) {
                    complete = false;
                    continue;
                }
                Value::Array(data)
            } else {
                Value::Object(data.into_iter().map(|k| (athlete(&k), k)).collect())
            };
            self.step(op, json!({"items":items,"id":id,"replace":refresh}))
                .await?;
        }
        Ok((complete && failed == 0, imported, failed))
    }
}
#[test]
fn supported_shapes_and_safe_filenames() {
    assert_eq!(
        photo_key(&json!({"id":null,"unique_id":"abc-123"})).as_deref(),
        Some("abc-123")
    );
    assert!(photo_key(&json!({"unique_id":"a/b"})).is_none());
    assert_eq!(
        photo_url(
            &json!({"urls":{"100":"https://small","2048":"https://large","4096":"http://ignored"}})
        ),
        Some("https://large")
    );
    assert!(streams(&json!({"altitude":{"data":[1,null]}})).is_none());
    assert_eq!(
        streams(&json!([{"type":"altitude","data":[4,5]}])).unwrap()["altitude"]["data"][1],
        5
    );
    assert!(!outdoors(&json!({"manual":true,"map":{"polyline":"xyz"}})));
}
