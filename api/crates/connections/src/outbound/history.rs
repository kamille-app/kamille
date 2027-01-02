//! The syncs of an account. Both views enforce visibility too.
use crate::core::history::{Position, Run, Search};
use chrono::NaiveDateTime;
use kamille_platform::database::{Error, record, scalar};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

/// The services that have a history. A check that began because somebody opened a page is
/// hidden while it runs, and its service is here all the same.
pub(crate) async fn services(
    pool: &PgPool,
    user: &str,
    calendar: bool,
) -> Result<Vec<String>, Error> {
    let services = scalar(
        "SELECT provider_slug FROM public.kamille_api_sync_services
          WHERE user_id = $1 AND ($2 OR provider_slug <> 'google-calendar')",
    );
    Ok(services.bind(user).bind(calendar).fetch_all(pool).await?)
}

/// Whether an account may use Google Calendar.
pub(crate) async fn calendar_enabled(pool: &PgPool, user: &str) -> Result<bool, Error> {
    let enabled =
        scalar("SELECT EXISTS(SELECT FROM public.kamille_api_calendar_enabled WHERE user_id=$1)");
    Ok(enabled.bind(user).fetch_one(pool).await?)
}

#[derive(FromRow)]
struct Row {
    provider_slug: String,
    id: Uuid,
    started_at: NaiveDateTime,
    finished_at: Option<NaiveDateTime>,
    status: String,
    changes: Option<Value>,
}
impl From<Row> for Run {
    fn from(row: Row) -> Self {
        Self {
            provider: row.provider_slug,
            id: row.id,
            started: row.started_at,
            finished: row.finished_at,
            status: row.status,
            summary: row.changes.and_then(|v| serde_json::from_value(v).ok()),
        }
    }
}

/// The newest syncs of these services before a position, one more than the limit. Without
/// `all`, those that certainly found nothing are left out.
pub(crate) async fn runs(
    pool: &PgPool,
    user: &str,
    services: &[&str],
    search: &Search<'_>,
    before: Option<Position>,
) -> Result<Vec<Run>, Error> {
    let candidates = if search.all { "" } else { " AND is_candidate" };
    let mut more = String::new();
    let mut place = 3;
    let mut bound = || {
        place += 1;
        place
    };
    if search.run.is_some() {
        more += &format!(" AND id = ${}", bound());
    }
    if before.is_some() {
        more += &format!(" AND (started_at, id) < (${}, ${})", bound(), bound());
    }
    // Bound each service's index scan before merging the results. Project the checked
    // summaries only for the IDs in this batch.
    let sql = format!(
        "WITH page AS (
           SELECT r.id FROM unnest($1::text[]) AS p(slug)
           CROSS JOIN LATERAL (
              SELECT id, started_at FROM public.kamille_api_sync_history
               WHERE user_id = $2 AND provider_slug = p.slug{candidates}{more}
               ORDER BY started_at DESC, id DESC LIMIT $3
           ) r ORDER BY r.started_at DESC, r.id DESC LIMIT $3)
         SELECT provider_slug, id, started_at, finished_at, status, changes
           FROM public.kamille_api_sync_history
          WHERE user_id = $2 AND provider_slug = ANY($1) AND id = ANY(ARRAY(SELECT id FROM page))
          ORDER BY started_at DESC, id DESC"
    );
    let mut query = record::<Row>(&sql)
        .bind(services)
        .bind(user)
        .bind((search.limit + 1) as i64);
    if let Some(run) = search.run {
        query = query.bind(run);
    }
    if let Some((time, id)) = before {
        query = query.bind(time).bind(id);
    }
    let rows = query.fetch_all(pool).await?;
    Ok(rows.into_iter().map(Run::from).collect())
}
