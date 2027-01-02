//! The diary of the app in the database. Only the stored image settings of TMDB are used here.
//! A page of the diary never asks TMDB and never starts a refresh of the catalogue.
use crate::core::diary::{Log, Page};
use chrono::NaiveDate;
use kamille_platform::{
    database::{Error, record},
    posters::Posters,
};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

// The log foreign key alone does not enforce ownership of the shelf entry.
const ROWS: &str = r#"SELECT l.id, l.season_number, l.watched_on,
       to_char(l.logged_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS logged_at,
       l.rating, l.rewatch, l.review, l.tags, l.version, e.liked,
       t.id AS title_id, t.kind, t.title, t.year, t.runtime_minutes, t.poster_path, t.credits,
       coalesce(l.watched_on, DATE '0001-01-01') AS day, l.logged_at AS stamp
  FROM watch_logs l
  JOIN watch_entries e ON e.id = l.entry_id AND e.user_id = l.user_id
  JOIN screen_titles t ON t.id = e.title_id
 WHERE l.user_id = $1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL"#;

#[derive(FromRow)]
struct Row {
    id: Uuid,
    season_number: Option<i32>,
    watched_on: Option<NaiveDate>,
    logged_at: String,
    rating: Option<i16>,
    rewatch: bool,
    review: Option<String>,
    tags: Vec<String>,
    version: i32,
    liked: bool,
    title_id: Uuid,
    kind: String,
    title: String,
    year: Option<i32>,
    runtime_minutes: Option<i32>,
    poster_path: Option<String>,
    credits: Option<Value>,
    keys: Vec<String>,
}

impl Row {
    fn log(self, posters: &Posters) -> Log {
        Log {
            id: self.id,
            season_number: self.season_number,
            watched_on: self.watched_on,
            logged_at: self.logged_at,
            rating: self.rating,
            rewatch: self.rewatch,
            review: self.review,
            tags: self.tags,
            version: self.version,
            liked: self.liked,
            title_id: self.title_id,
            kind: self.kind,
            title: self.title,
            year: self.year,
            runtime_minutes: self.runtime_minutes,
            poster: posters.url(self.poster_path.as_deref()),
            credits: self.credits,
            keys: self.keys,
        }
    }
}

/// One entry, if the account has it.
pub(crate) async fn entry(pool: &PgPool, user: &str, id: Uuid) -> Result<Option<Log>, Error> {
    let sql = format!("SELECT d.*, ARRAY[]::text[] AS keys FROM ({ROWS} AND l.id = $2) d");
    let row = record::<Row>(&sql).bind(user).bind(id);
    let Some(row) = row.fetch_optional(pool).await? else {
        return Ok(None);
    };
    Ok(Some(row.log(&Posters::load(pool).await?)))
}

// Preserve the microsecond order for cursor comparisons. The response itself
// carries only the milliseconds exposed by a JS Date. Only constants vary in SQL.
fn list_sql(sort: &str) -> String {
    let (key, order, before, same) = match sort {
        "rating" => (
            "coalesce(rating,0)::text,",
            "coalesce(rating,0) DESC,",
            "coalesce(rating,0) < $5[1]::integer OR",
            "coalesce(rating,0) = $5[1]::integer AND",
        ),
        "title" => (
            "lower(title),",
            "lower(title),",
            "lower(title) > $5[1] OR",
            "lower(title) = $5[1] AND",
        ),
        _ => ("", "", "", ""),
    };
    // First key is the optional title/rating, then day, timestamp, id.
    format!(
        "WITH diary AS ({ROWS}
        AND ($2::text IS NULL OR e.kind = $2)
        AND ($3::text IS NULL OR l.watched_on >= $3::date)
        AND ($4::text IS NULL OR l.watched_on <= $4::date))
      SELECT diary.*, ARRAY['diary', $6::text, {key} day::text,
                 to_char(stamp, 'YYYY-MM-DD HH24:MI:SS.US'), id::text] AS keys
      FROM diary WHERE $5::text[] IS NULL OR {before} ({same}
         ((day,stamp) < ($5[2]::date,$5[3]::timestamp) OR
         ((day,stamp) = ($5[2]::date,$5[3]::timestamp) AND id > $5[4]::uuid)))
      ORDER BY {order} day DESC, stamp DESC, id
      LIMIT $7"
    )
}

/// The entries of a page, and one more if there is a next page.
pub(crate) async fn page(pool: &PgPool, user: &str, page: &Page<'_>) -> Result<Vec<Log>, Error> {
    let after = page.after.as_ref().map(|keys| &keys[keys.len() - 4..]);
    let rows = record::<Row>(&list_sql(page.sort))
        .bind(user)
        .bind(page.kind)
        .bind(page.from)
        .bind(page.to)
        .bind(after)
        .bind(page.sort)
        .bind(page.limit as i64 + 1)
        .fetch_all(pool)
        .await?;
    let posters = Posters::load(pool).await?;
    Ok(rows.into_iter().map(|row| row.log(&posters)).collect())
}
