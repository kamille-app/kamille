//! Provider reads share the existing restricted worker pool. Expose typed
//! operations to HTTP without making the pool available to route handlers.
use super::{Runtime, covers, hardcover, storage::Store};
use kamille_platform::database::{BUSY, state};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Clone)]
pub struct Catalogue(pub(super) PgPool);

impl Runtime {
    pub fn catalogue(&self) -> Catalogue {
        Catalogue(self.db.clone())
    }
}

#[derive(Debug)]
pub enum Error {
    Unavailable,
    /// The provider, or its limit.
    Busy,
    /// The database was busy. Only the catalogue is written here, so this can be
    /// asked again.
    Waited,
    Missing,
}
impl From<()> for Error {
    fn from(_: ()) -> Self {
        Self::Unavailable
    }
}
impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        match state(&error).as_deref() {
            Some(BUSY) => Self::Waited,
            _ => Self::Unavailable,
        }
    }
}

impl Catalogue {
    pub async fn editions(&self, isbn: &str) -> Result<Vec<Uuid>, Error> {
        let rows =
            sqlx::query_scalar::<_, Value>("SELECT public.kamille_worker_book_lookup(NULL,$1)")
                .bind(isbn)
                .fetch_one(&self.0)
                .await?;
        Ok(rows
            .as_array()
            .ok_or(())?
            .iter()
            .filter_map(|r| r["id"].as_str()?.parse().ok())
            .collect())
    }
    pub async fn search_books(
        &self,
        user: &str,
        query: &str,
        key: &str,
        shared: bool,
    ) -> Result<Vec<Value>, Error> {
        hardcover::interactive::search(&self.0, user, query, key, shared).await
    }
    pub async fn book(&self, user: &str, id: i32) -> Result<(Uuid, Option<String>), Error> {
        hardcover::interactive::ensure(&self.0, user, id).await
    }
    pub async fn cover(&self, user: &str, id: Uuid, url: String, store: &impl Store) {
        covers::for_shelf(&self.0, store, user, id, url).await;
    }
}

#[cfg(feature = "queue-rehearsal")]
impl Catalogue {
    pub fn rehearsal(db: PgPool) -> Self {
        Self(db)
    }
}
