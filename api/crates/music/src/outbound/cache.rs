//! What Kamille keeps of a library, encrypted, behind one SQL function that only
//! the writer may call.
use crate::core::{
    Sealed,
    connection::Status,
    details::{Details, Item, Resources},
    insights::Source,
    listening::Listed,
    playlists::{Row, Track, view},
    search::matches,
    time::DAY,
};
use chrono::Utc;
use kamille_platform::{
    database::{Error, scalar},
    integration_key::Key,
    settings,
};
use kamille_shared::json::Malformed;
use serde::{Deserialize, de::DeserializeOwned};
use sqlx::{PgPool, types::Json};
use std::collections::HashSet;

/// The details of one item, as they are stored.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    kind: String,
    id: String,
    expires_at: i64,
    #[serde(flatten)]
    sealed: Sealed,
}

pub(crate) struct Cache {
    pool: PgPool,
    user: String,
    pub binding: String,
    pub days: i32,
    pub library: bool,
    key: Option<Key>,
}
#[derive(Deserialize)]
struct Account {
    binding: String,
    /// Whether the liked songs may be read.
    library: bool,
}
impl Cache {
    /// The cache of a connected account, through the writer's pool.
    pub async fn load(pool: PgPool, user: &str) -> Result<Option<Self>, Error> {
        let Some(account) = Self::account(&pool, user).await? else {
            return Ok(None);
        };
        Ok(Some(Self {
            binding: account.binding,
            library: account.library,
            days: settings::spotify_retention_days().map_err(|_| Error::Unusable)?,
            key: Key::load(),
            pool,
            user: user.into(),
        }))
    }
    async fn account(pool: &PgPool, user: &str) -> Result<Option<Account>, Error> {
        let account: Option<Json<Account>> =
            scalar("SELECT public.kamille_api_music_cache($1,NULL,'account',NULL,NULL,0,0)")
                .bind(user)
                .fetch_one(pool)
                .await?;
        Ok(account.map(|Json(account)| account))
    }
    pub async fn current(&self) -> Result<bool, Error> {
        let account = Self::account(&self.pool, &self.user).await?;
        Ok(account.is_some_and(|account| account.binding == self.binding))
    }
    pub fn ttl(&self) -> i64 {
        i64::from(self.days) * DAY
    }
    /// Nothing if the connection is another one by now.
    async fn fetch<T: DeserializeOwned + Send + Unpin + 'static>(
        &self,
        kind: &str,
        ids: Option<&[String]>,
        after: Option<&str>,
        pos: i64,
    ) -> Result<Vec<T>, Error> {
        let found: Option<Json<Vec<T>>> =
            scalar("SELECT public.kamille_api_music_cache($1,$2,$3,$4,$5,$6,$7)")
                .bind(&self.user)
                .bind(&self.binding)
                .bind(kind)
                .bind(ids)
                .bind(after)
                .bind(pos)
                .bind(self.days)
                .fetch_one(&self.pool)
                .await?;
        Ok(found.map(|Json(rows)| rows).unwrap_or_default())
    }
    /// The rankings, and the playlists of the library.
    pub async fn lists(&self) -> Result<Vec<Listed>, Error> {
        self.fetch("lists", None, None, 0).await
    }
    pub async fn sources(&self) -> Result<Vec<Source>, Error> {
        self.fetch("sources", None, None, 0).await
    }
    pub fn open<T: DeserializeOwned>(&self, sealed: &Sealed) -> Result<T, Error> {
        let key = self.key.as_ref().ok_or(Error::Unusable)?;
        let text = key.open(&sealed.enc, &sealed.iv).ok_or(Malformed)?;
        serde_json::from_str(&text).map_err(|_| Malformed.into())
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
                for row in self.fetch::<Stored>("items", Some(ids), None, 0).await? {
                    let Stored { kind, id, .. } = row;
                    if related && !matches!(&*kind, "album" | "artist") {
                        continue;
                    }
                    let mut details: Details = match self.open(&row.sealed) {
                        Ok(v) => v,
                        Err(_) if dashboard => continue,
                        Err(e) => return Err(e),
                    };
                    if dashboard {
                        if details.name.trim().is_empty() {
                            continue;
                        }
                        if kind == "track" {
                            details.artist_ids.get_or_insert_with(Vec::new);
                        }
                    }
                    if !related {
                        batch.extend(details.album_id.iter().cloned());
                        batch.extend(details.artist_ids.iter().flatten().cloned());
                    }
                    let item = Item {
                        url: format!("https://open.spotify.com/{kind}/{id}"),
                        id,
                        expires_at: row.expires_at,
                        details,
                    };
                    assets.insert(&kind, item);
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
    mut take: impl FnMut(&str, Track),
) -> Result<(), Error> {
    let page = words.is_empty();
    let ids = playlist.map(|id| [id.to_string()]);
    let ids = ids.as_ref().map(|ids| ids.as_slice());
    let mut after: Option<Row> = None;
    loop {
        let kind = if page { "page" } else { "scan" };
        let (list, position) = match &after {
            Some(last) => (Some(last.playlist.as_str()), last.position),
            None => (None, offset),
        };
        let mut rows: Vec<Row> = cache.fetch(kind, ids, list, position).await?;
        let songs = rows.iter().filter(|row| row.kind == "track");
        let assets = cache
            .resources(songs.filter_map(|row| row.id.as_deref()))
            .await?;
        let now = Utc::now().timestamp_millis();
        for row in &rows {
            let track = view(row, &assets, now, |sealed| cache.open(sealed))?;
            if page || matches(&track, words) {
                take(&row.playlist, track)
            }
        }
        if page || rows.len() < 1000 {
            return Ok(());
        }
        after = rows.pop();
    }
}

/// How the connection is, without anything of Spotify's own. None without one.
pub(crate) async fn connection(pool: &PgPool, user: &str) -> Result<Option<Status>, Error> {
    let status: Option<Json<Status>> =
        scalar("SELECT public.kamille_api_music_cache($1,NULL,'connection',NULL,NULL,0,0)")
            .bind(user)
            .fetch_one(pool)
            .await?;
    Ok(status.map(|Json(status)| status))
}
