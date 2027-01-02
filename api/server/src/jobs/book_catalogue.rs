//! What the website and the app ask Hardcover while a request waits. Each keeps what it
//! finds in the catalogue.
use super::{covers, hardcover};
use kamille_platform::{
    catalogue::{Catalogue, Error},
    cover_store::Covers,
};
use serde_json::Value;
use uuid::Uuid;

/// The books here that have an edition with this ISBN.
pub async fn editions(catalogue: &Catalogue, isbn: &str) -> Result<Vec<Uuid>, Error> {
    let rows = sqlx::query_scalar::<_, Value>("SELECT public.kamille_worker_book_lookup(NULL,$1)")
        .bind(isbn)
        .fetch_one(catalogue.db())
        .await?;
    Ok(rows
        .as_array()
        .ok_or(())?
        .iter()
        .filter_map(|r| r["id"].as_str()?.parse().ok())
        .collect())
}

pub async fn search(
    catalogue: &Catalogue,
    user: &str,
    query: &str,
    key: &str,
    shared: bool,
) -> Result<Vec<Value>, Error> {
    hardcover::interactive::search(catalogue.db(), user, query, key, shared).await
}

/// The ID of a book here, and the address of a cover that is not stored yet.
pub async fn book(
    catalogue: &Catalogue,
    user: &str,
    id: i32,
) -> Result<(Uuid, Option<String>), Error> {
    hardcover::interactive::ensure(catalogue.db(), user, id).await
}

pub async fn cover(catalogue: &Catalogue, user: &str, id: Uuid, url: String, store: &impl Covers) {
    covers::for_shelf(catalogue.db(), store, user, id, url).await;
}
