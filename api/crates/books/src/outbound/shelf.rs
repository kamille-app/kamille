//! The shelf of the app in the database. The address of a cover that is a file here is signed
//! for the person who reads.
use super::entries::sessions;
use crate::core::{
    entries::Session,
    shelf::{Book, Page},
};
use kamille_platform::{
    database::{Error, record},
    files,
};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use std::collections::HashMap;
use uuid::Uuid;

// Bind the owner and optional public CDN base in both queries. The view
// supplies a key only for a public file that is ready to serve.
const SHELF: &str = r#"SELECT e.id AS entry_id, e.updated_at, e.added_at,
       to_char(e.added_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS added,
       e.status, e.rating::float8, e.review, e.review_has_spoilers, e.private_notes,
       e.owned, e.visibility, e.version, b.hardcover_book_id, b.title, b.subtitle,
       b.authors, b.series_name, b.series_position, b.first_publication_year AS year,
       b.page_count, b.audio_seconds, b.isbn_13, b.hardcover_slug, b.cover_ready,
       CASE WHEN b.public_cover_key IS NOT NULL AND $2::text IS NOT NULL
              THEN $2 || '/' || b.public_cover_key
            WHEN b.cover_ready THEN '/api/files/' || b.cover_file_id::text || '/view'
            WHEN starts_with(b.cover_source_url, 'https://')
              THEN b.cover_source_url END AS cover_url,
       EXISTS (SELECT 1 FROM public.kamille_api_mobile_hardcover WHERE user_id = $1)
         AND EXISTS (SELECT 1 FROM reading_links l
                      WHERE l.user_id = e.user_id AND l.local_id = e.id AND l.kind = 'entry') AS synced
  FROM reading_entries e JOIN public.kamille_api_books b ON b.id = e.book_id
 WHERE e.user_id = $1 AND e.deleted_at IS NULL"#;

#[derive(FromRow)]
struct Row {
    entry_id: Uuid,
    hardcover_book_id: i32,
    title: String,
    subtitle: Option<String>,
    authors: Vec<String>,
    series_name: Option<String>,
    series_position: Option<String>,
    year: Option<i32>,
    page_count: Option<i32>,
    audio_seconds: Option<i32>,
    isbn_13: Option<String>,
    hardcover_slug: Option<String>,
    cover_url: Option<String>,
    status: String,
    rating: Option<f64>,
    review: Option<String>,
    review_has_spoilers: bool,
    private_notes: Option<String>,
    owned: bool,
    visibility: String,
    synced: bool,
    added: String,
    version: i32,
    keys: Vec<String>,
}
impl From<Row> for Book {
    fn from(row: Row) -> Self {
        Self {
            entry_id: row.entry_id,
            hardcover_book_id: row.hardcover_book_id,
            title: row.title,
            subtitle: row.subtitle,
            authors: row.authors,
            series_name: row.series_name,
            series_position: row.series_position,
            year: row.year,
            page_count: row.page_count,
            audio_seconds: row.audio_seconds,
            isbn_13: row.isbn_13,
            hardcover_slug: row.hardcover_slug,
            cover_url: row.cover_url,
            status: row.status,
            rating: row.rating,
            review: row.review,
            review_has_spoilers: row.review_has_spoilers,
            private_notes: row.private_notes,
            owned: row.owned,
            visibility: row.visibility,
            synced: row.synced,
            added: row.added,
            version: row.version,
            keys: row.keys,
        }
    }
}

async fn present(
    writer: Option<&PgPool>,
    user: &str,
    book: &Book,
    sessions: &HashMap<Uuid, Vec<Session>>,
) -> Value {
    let sessions = sessions.get(&book.entry_id).map_or(&[][..], Vec::as_slice);
    let mut item = book.present(sessions);
    files::book_cover(writer, user, &mut item).await;
    item
}

/// One book, by its number at Hardcover. Ignored books are hidden from lists but still
/// addressable by their owner.
pub(crate) async fn book(
    pool: &PgPool,
    writer: Option<&PgPool>,
    user: &str,
    id: i32,
) -> Result<Option<Value>, Error> {
    let sql = format!(
        "SELECT shelf.*, ARRAY[]::text[] AS keys FROM ({SHELF} AND b.hardcover_book_id = $3) shelf"
    );
    let row = record::<Row>(&sql).bind(user).bind(files::public_base());
    let Some(row) = row.bind(id).fetch_optional(pool).await? else {
        return Ok(None);
    };
    let book = Book::from(row);
    let sessions = sessions(pool, user, &[book.entry_id]).await?;
    Ok(Some(present(writer, user, &book, &sessions).await))
}

// Only static SQL fragments vary. The sort, cursor keys and all other
// request values are bound. Keep microseconds for seeking even though the
// mobile response displays milliseconds. UUID ties always run ascending.
fn list_sql(sort: &str) -> String {
    let (keys, order, past) = match sort {
        "title" => (
            "lower(title)",
            "lower(title), entry_id",
            "(lower(title), entry_id) > ($4[1], $4[2]::uuid)",
        ),
        "added" => (
            "to_char(added_at, 'YYYY-MM-DD HH24:MI:SS.US')",
            "added_at DESC, entry_id",
            "added_at < $4[1]::timestamp OR (added_at = $4[1]::timestamp AND entry_id > $4[2]::uuid)",
        ),
        "finished" => (
            "finished::text, to_char(updated_at, 'YYYY-MM-DD HH24:MI:SS.US')",
            "finished DESC, updated_at DESC, entry_id",
            "(finished, updated_at) < ($4[1]::date, $4[2]::timestamp) OR
             ((finished, updated_at) = ($4[1]::date, $4[2]::timestamp) AND entry_id > $4[3]::uuid)",
        ),
        _ => (
            "to_char(updated_at, 'YYYY-MM-DD HH24:MI:SS.US')",
            "updated_at DESC, entry_id",
            "updated_at < $4[1]::timestamp OR (updated_at = $4[1]::timestamp AND entry_id > $4[2]::uuid)",
        ),
    };
    let finishes = if sort == "finished" {
        "CROSS JOIN LATERAL (
             SELECT coalesce(max(s.finished_on), DATE '0001-01-01') AS finished
               FROM reading_sessions s
              WHERE s.entry_id = shelf.entry_id AND s.user_id = $1 AND s.deleted_at IS NULL
         ) latest"
    } else {
        ""
    };
    format!(
        "WITH shelf AS ({SHELF} AND e.status <> 'ignored'
                 AND (cardinality($3::text[]) = 0 OR e.status = ANY($3)))
             SELECT shelf.*, ARRAY['books', $5::text, {keys}, entry_id::text] AS keys
               FROM shelf {finishes}
              WHERE $4::text[] IS NULL OR {past}
              ORDER BY {order}
              LIMIT $6"
    )
}

/// The books of a page, and the keys of the last one if there is a next page.
pub(crate) async fn page(
    pool: &PgPool,
    writer: Option<&PgPool>,
    user: &str,
    page: Page<'_>,
) -> Result<(Vec<Value>, Option<Vec<String>>), Error> {
    let rows = record::<Row>(&list_sql(page.sort))
        .bind(user)
        .bind(files::public_base())
        .bind(page.statuses)
        .bind(page.after.as_ref().map(|parts| &parts[2..]))
        .bind(page.sort)
        .bind(page.limit as i64 + 1)
        .fetch_all(pool)
        .await?;
    let mut books: Vec<_> = rows.into_iter().map(Book::from).collect();
    let next = (books.len() > page.limit).then(|| books[page.limit - 1].keys.clone());
    books.truncate(page.limit);
    let ids: Vec<_> = books.iter().map(|book| book.entry_id).collect();
    let sessions = sessions(pool, user, &ids).await?;
    let mut items = vec![];
    for book in &books {
        items.push(present(writer, user, book, &sessions).await);
    }
    Ok((items, next))
}
