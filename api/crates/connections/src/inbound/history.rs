//! One page of the history, for every address that has one.
use crate::{
    core::history::{Page, Search, View, name},
    outbound::history,
};
use chrono::Utc;
use kamille_platform::database::Error;
use serde_json::Value;
use sqlx::PgPool;

/// A service or a sync that this version does not know is left out.
pub(super) async fn page(
    pool: &PgPool,
    user: &str,
    search: &Search<'_>,
    view: View,
) -> Result<Value, Error> {
    let website = view == View::Website;
    let slugs = history::services(pool, user, website).await?;
    let named = slugs.iter().map(|slug| (name(slug), slug.as_str()));
    let services: Vec<_> = named
        .filter_map(|(name, slug)| Some((name?, slug)))
        .collect();
    let asked = services.iter().map(|(_, slug)| *slug);
    let asked: Vec<_> = asked
        .filter(|slug| search.provider.is_none_or(|provider| provider == *slug))
        .collect();
    let mut page = Page::new(search, view);
    // Some of what the database returns can be quiet, so a page may need several looks.
    for _ in 0..5 {
        if asked.is_empty() {
            break;
        }
        let runs = history::runs(pool, user, &asked, search, page.seen).await?;
        if page.add(&runs, Utc::now()) {
            break;
        }
    }
    let services = (website && search.after.is_none()).then_some(services);
    Ok(page.answer(services))
}
