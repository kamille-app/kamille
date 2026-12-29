use super::*;
use serde::{Deserialize, Serialize};

pub(in crate::public) struct Cache {
    pool: PgPool,
    user: String,
    pub binding: String,
    pub days: i32,
    pub library: bool,
    key: Option<Key>,
}
impl Cache {
    pub async fn load(writer: Writer, user: &str) -> Result<Option<Self>, ApiError> {
        let pool = writer
            .0
            .ok_or(ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, FAILED))?;
        let Some(account) = Self::account(&pool, user).await? else {
            return Ok(None);
        };
        Ok(Some(Self {
            binding: account["binding"].as_str().ok_or_else(failed)?.into(),
            library: account["library"] == true,
            days: days()?,
            key: Key::load(),
            pool,
            user: user.into(),
        }))
    }
    async fn account(pool: &PgPool, user: &str) -> Result<Option<Value>, ApiError> {
        sqlx::query_scalar("SELECT public.kamille_api_music_cache($1,NULL,'account',NULL,NULL,0,0)")
            .bind(user)
            .persistent(*PREPARE)
            .fetch_one(pool)
            .await
            .map_err(db)
    }
    pub async fn current(&self) -> Result<bool, ApiError> {
        Ok(Self::account(&self.pool, &self.user)
            .await?
            .is_some_and(|a| a["binding"] == self.binding))
    }
    pub fn ttl(&self) -> i64 {
        i64::from(self.days) * DAY
    }
    pub async fn fetch(
        &self,
        kind: &str,
        ids: Option<&[String]>,
        after: Option<&str>,
        pos: i64,
    ) -> Result<Value, ApiError> {
        let result: Option<Value> =
            sqlx::query_scalar("SELECT public.kamille_api_music_cache($1,$2,$3,$4,$5,$6,$7)")
                .bind(&self.user)
                .bind(&self.binding)
                .bind(kind)
                .bind(ids)
                .bind(after)
                .bind(pos)
                .bind(self.days)
                .persistent(*PREPARE)
                .fetch_one(&self.pool)
                .await
                .map_err(db)?;
        Ok(result.unwrap_or(Value::Null))
    }
    pub async fn read(&self, pool: &PgPool, id: &str) -> Result<Value, ApiError> {
        Ok(sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object(
          'listed',floor(extract(epoch FROM listed_until)*1000),'read',floor(extract(epoch FROM read_until)*1000),
          'count',item_count,'refused',refused,'complete',complete,'refreshing',refreshing,'stored',stored)
          FROM public.kamille_api_music_playlists WHERE user_id=$1 AND binding=$2 AND playlist_id=$3")
            .bind(&self.user).bind(&self.binding).bind(id).persistent(*PREPARE).fetch_optional(pool).await.map_err(db)?
            .unwrap_or(Value::Null))
    }
    pub fn liked(&self, read: &Value) -> Value {
        let mut item = json!({"id":LIKED,"name":"Liked Songs","url":"https://open.spotify.com/collection/tracks","image":null,
            "expiresAt":read["read"].as_i64().unwrap_or_else(||now()+self.ttl())});
        if !read["count"].is_null() {
            item["count"] = read["count"].clone()
        }
        item
    }
    pub fn decrypt<T: serde::de::DeserializeOwned>(&self, row: &Value) -> Result<T, ApiError> {
        let plain = self
            .key
            .as_ref()
            .ok_or_else(failed)?
            .open(
                row["enc"].as_str().ok_or_else(failed)?,
                row["iv"].as_str().ok_or_else(failed)?,
            )
            .ok_or_else(failed)?;
        serde_json::from_str(&plain).map_err(|_| failed())
    }
    pub async fn resources<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Result<Resources, ApiError> {
        self.load_items(ids, false).await
    }
    pub async fn load_items<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a str>,
        dashboard: bool,
    ) -> Result<Resources, ApiError> {
        let mut batch = ids.into_iter().map(str::to_owned).collect::<HashSet<_>>();
        let mut assets = Resources::default();
        // Relations are shallow. Only an album and artists may be attached.
        for related in [false, true] {
            for ids in std::mem::take(&mut batch)
                .into_iter()
                .collect::<Vec<_>>()
                .chunks(5000)
            {
                let items = self.fetch("items", Some(ids), None, 0).await?;
                for item in rows(&items) {
                    let kind = item["kind"].as_str().ok_or_else(failed)?;
                    let id = item["id"].as_str().ok_or_else(failed)?;
                    if related && !matches!(kind, "album" | "artist") {
                        continue;
                    }
                    let mut detail: Details = match self.decrypt(item) {
                        Ok(v) => v,
                        Err(_) if dashboard => continue,
                        Err(e) => return Err(e),
                    };
                    if dashboard {
                        if detail.name.trim().is_empty() {
                            continue;
                        }
                        if kind == "track" {
                            detail.artist_ids.get_or_insert_with(Vec::new);
                        }
                    }
                    let genre = if dashboard && kind == "artist" {
                        detail
                            .genre
                            .as_deref()
                            .into_iter()
                            .chain(detail.genres.iter().flatten().map(String::as_str))
                            .map(str::trim)
                            .find(|s| !s.is_empty())
                            .map(str::to_owned)
                    } else {
                        None
                    };
                    if !related {
                        batch.extend(detail.album_id.iter().cloned());
                        batch.extend(detail.artist_ids.iter().flatten().cloned());
                    }
                    let mut data = serde_json::to_value(detail).map_err(|_| failed())?;
                    if let Some(genre) = genre {
                        data["genre"] = json!(genre)
                    }
                    data["id"] = json!(id);
                    data["url"] = json!(format!("https://open.spotify.com/{kind}/{id}"));
                    data["expiresAt"] = item["expiresAt"].clone();
                    assets
                        .0
                        .entry(kind.to_owned())
                        .or_default()
                        .insert(id.to_owned(), data);
                }
            }
        }
        Ok(assets)
    }
}

// Deserialize the allowlist instead of forwarding arbitrary cache documents.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    album_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    artist_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing)]
    genre: Option<String>,
    #[serde(skip_serializing)]
    genres: Option<Vec<String>>,
}

#[derive(Default)]
pub(in crate::public) struct Resources(HashMap<String, HashMap<String, Value>>);
impl Resources {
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
