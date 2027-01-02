//! One page of the history, for every address that has one.
use crate::{
    core::history::{CALENDAR, Page, Search, Then, View, name},
    outbound::history,
};
use chrono::Utc;
use kamille_platform::database::Error;
use serde_json::Value;
use sqlx::PgPool;

pub(super) enum Found {
    Page(Value),
    /// The account may not use the service that it asks for.
    Hidden,
    /// There is a service or a sync that this version cannot show.
    Unknown,
}

pub(super) async fn page(
    pool: &PgPool,
    user: &str,
    search: &Search<'_>,
    view: View,
) -> Result<Found, Error> {
    let website = view == View::Website;
    let slugs = history::services(pool, user, website).await?;
    let mut services = Vec::new();
    for slug in &slugs {
        match name(slug) {
            Some(name) => services.push((name, slug.as_str())),
            // The view masks unknown providers with a sentinel.
            None if website => return Ok(Found::Unknown),
            None => {}
        }
    }
    if search.provider == Some(CALENDAR) && !history::calendar_enabled(pool, user).await? {
        return Ok(Found::Hidden);
    }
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
        match page.add(&runs, Utc::now()) {
            Then::LookFurther => {}
            Then::Done => break,
            Then::Unknown => return Ok(Found::Unknown),
        }
    }
    let services = (website && search.after.is_none()).then_some(services);
    Ok(Found::Page(page.answer(services)))
}
