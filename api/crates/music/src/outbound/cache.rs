//! What Kamille keeps of a library, encrypted, behind one SQL function that only
//! the writer may call.
use super::Error;
use crate::core::{
    Malformed,
    details::{Details, Resources},
    playlists::view,
    search::matches,
    time::DAY,
};
use kamille_platform::{database::PREPARE, integration_key::Key, settings};
use kamille_shared::json::rows;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;

pub(crate) struct Cache {
    pool: PgPool,
    user: String,
    pub binding: String,
    pub days: i32,
    pub library: bool,
    key: Option<Key>,
}
impl Cache {
    /// The cache of a connected account, through the writer's pool.
    pub async fn load(pool: PgPool, user: &str) -> Result<Option<Self>, Error> {
        let Some(account) = Self::account(&pool, user).await? else {
            return Ok(None);
        };
        Ok(Some(Self {
            binding: account["binding"].as_str().ok_or(Malformed)?.into(),
            library: account["library"] == true,
            days: settings::spotify_retention_days().map_err(|_| Error::Unusable)?,
            key: Key::load(),
            pool,
            user: user.into(),
        }))
    }
    async fn account(pool: &PgPool, user: &str) -> Result<Option<Value>, Error> {
        Ok(sqlx::query_scalar(
            "SELECT public.kamille_api_music_cache($1,NULL,'account',NULL,NULL,0,0)",
        )
        .bind(user)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await?)
    }
    pub async fn current(&self) -> Result<bool, Error> {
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
    ) -> Result<Value, Error> {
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
                .await?;
        Ok(result.unwrap_or(Value::Null))
    }
    pub fn decrypt<T: serde::de::DeserializeOwned>(&self, row: &Value) -> Result<T, Error> {
        let plain = self
            .key
            .as_ref()
            .ok_or(Error::Unusable)?
            .open(
                row["enc"].as_str().ok_or(Malformed)?,
                row["iv"].as_str().ok_or(Malformed)?,
            )
            .ok_or(Malformed)?;
        serde_json::from_str(&plain).map_err(|_| Malformed.into())
    }
    pub async fn resources<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Result<Resources, Error> {
        self.load_items(ids, false).await
    }
    pub async fn load_items<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a str>,
        dashboard: bool,
    ) -> Result<Resources, Error> {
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
                    let kind = item["kind"].as_str().ok_or(Malformed)?;
                    let id = item["id"].as_str().ok_or(Malformed)?;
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
                    let mut data = serde_json::to_value(detail).map_err(|_| Malformed)?;
                    if let Some(genre) = genre {
                        data["genre"] = json!(genre)
                    }
                    data["id"] = json!(id);
                    data["url"] = json!(format!("https://open.spotify.com/{kind}/{id}"));
                    data["expiresAt"] = item["expiresAt"].clone();
                    assets.insert(kind, id, data);
                }
            }
        }
        Ok(assets)
    }
}

// Only hold one batch of encrypted rows and their song details. The
// unfiltered case asks Postgres for a single page, never the full library.
pub(crate) async fn scan(
    cache: &Cache,
    playlist: Option<&str>,
    words: &[String],
    offset: i64,
    mut take: impl FnMut(&str, Value),
) -> Result<(), Error> {
    let page = words.is_empty();
    let ids = playlist.map(|id| [id.to_string()]);
    let mut after: Option<String> = None;
    let mut position = offset;
    loop {
        let block = cache
            .fetch(
                if page { "page" } else { "scan" },
                ids.as_ref().map(|ids| ids.as_slice()),
                after.as_deref(),
                position,
            )
            .await?;
        let tracks = rows(&block);
        let assets = cache
            .resources(
                tracks
                    .iter()
                    .filter(|r| r["kind"] == "track")
                    .filter_map(|r| r["id"].as_str()),
            )
            .await?;
        for row in tracks {
            let track = view(&assets, row, |row| cache.decrypt(row))?;
            if page || matches(&track, words) {
                take(row["playlist"].as_str().ok_or(Malformed)?, track)
            }
        }
        if page || tracks.len() < 1000 {
            break;
        }
        let last = &tracks[tracks.len() - 1];
        after = Some(last["playlist"].as_str().ok_or(Malformed)?.to_owned());
        position = last["position"].as_i64().ok_or(Malformed)?;
    }
    Ok(())
}

/// How the connection is, without anything of Spotify's own. None without one.
pub(crate) async fn connection(pool: &PgPool, user: &str) -> Result<Option<Value>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT public.kamille_api_music_cache($1,NULL,'connection',NULL,NULL,0,0)",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await?)
}
