//! The shelf of the website in the database. `S3_PUBLIC_BASE_URL` is the address of the public
//! files there, and without it a cover comes from `/api/files/{id}/view`. This reads only what is
//! stored, without the keys of the storage and without a request to Hardcover.
use crate::core::entries::{Book, Entry, Session};
use chrono::NaiveDate;
use kamille_platform::{
    database::{Error, record},
    files,
};
use sqlx::{FromRow, PgPool};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(FromRow)]
struct BookRow {
    #[sqlx(rename = "book_id")]
    id: Uuid,
    hardcover_book_id: i32,
    title: String,
    subtitle: Option<String>,
    authors: Vec<String>,
    series_name: Option<String>,
    series_position: Option<String>,
    page_count: Option<i32>,
    audio_seconds: Option<i32>,
    isbn13: Option<String>,
    isbn10: Option<String>,
    year: Option<i32>,
    slug: Option<String>,
    cover_file_id: Option<Uuid>,
    cover_source_url: Option<String>,
    default_edition_id: Option<i32>,
    cover_url: Option<String>,
}
#[derive(FromRow)]
struct EntryRow {
    id: Uuid,
    status: String,
    rating: Option<f64>,
    review: Option<String>,
    review_has_spoilers: bool,
    private_notes: Option<String>,
    owned: bool,
    visibility: String,
    added_at: String,
    version: i32,
    #[sqlx(flatten)]
    book: BookRow,
    hardcover_linked: bool,
}
#[derive(FromRow)]
struct SessionRow {
    id: Uuid,
    entry_id: Uuid,
    started_on: Option<NaiveDate>,
    finished_on: Option<NaiveDate>,
    finish_precision: Option<i16>,
    paused_on: Option<NaiveDate>,
    progress_pages: Option<i32>,
    progress_seconds: Option<i32>,
    progress_percent: Option<f64>,
    edition_id: Option<i32>,
    version: i32,
}
impl From<SessionRow> for Session {
    fn from(row: SessionRow) -> Self {
        Self {
            id: row.id,
            entry_id: row.entry_id,
            started_on: row.started_on,
            finished_on: row.finished_on,
            finish_precision: row.finish_precision,
            paused_on: row.paused_on,
            progress_pages: row.progress_pages,
            progress_seconds: row.progress_seconds,
            progress_percent: row.progress_percent,
            edition_id: row.edition_id,
            version: row.version,
        }
    }
}
impl EntryRow {
    fn with(self, sessions: Vec<Session>) -> Entry {
        let book = self.book;
        Entry {
            id: self.id,
            status: self.status,
            rating: self.rating,
            review: self.review,
            review_has_spoilers: self.review_has_spoilers,
            private_notes: self.private_notes,
            owned: self.owned,
            visibility: self.visibility,
            added_at: self.added_at,
            version: self.version,
            book: Book {
                id: book.id,
                hardcover_book_id: book.hardcover_book_id,
                title: book.title,
                subtitle: book.subtitle,
                authors: book.authors,
                series_name: book.series_name,
                series_position: book.series_position,
                page_count: book.page_count,
                audio_seconds: book.audio_seconds,
                isbn13: book.isbn13,
                isbn10: book.isbn10,
                year: book.year,
                slug: book.slug,
                cover_file_id: book.cover_file_id,
                cover_source_url: book.cover_source_url,
                default_edition_id: book.default_edition_id,
                cover_url: book.cover_url,
            },
            sessions,
            hardcover_linked: self.hardcover_linked,
        }
    }
}

/// The shelf, or the books with one status, or one entry.
// Batch the sessions separately so each book and its potentially long review
// or notes travels over the database connection only once.
pub(crate) async fn entries(
    pool: &PgPool,
    user: &str,
    status: Option<&str>,
    id: Option<Uuid>,
) -> Result<Vec<Entry>, Error> {
    let rows = record::<EntryRow>(
        r#"SELECT e.id, e.status, e.rating::float8 AS rating, e.review,
                  e.review_has_spoilers, e.private_notes, e.owned, e.visibility,
                  to_char(e.added_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS added_at,
                  e.version, e.book_id, b.hardcover_book_id, b.title, b.subtitle,
                  b.authors, b.series_name, b.series_position, b.page_count, b.audio_seconds,
                  b.isbn_13 AS isbn13, b.isbn_10 AS isbn10, b.first_publication_year AS year,
                  b.hardcover_slug AS slug, b.cover_file_id, b.cover_source_url, b.default_edition_id,
                  CASE
                    WHEN b.public_cover_key IS NOT NULL AND $4::text IS NOT NULL
                      THEN $4 || '/' || b.public_cover_key
                    WHEN b.cover_ready THEN '/api/files/' || b.cover_file_id::text || '/view'
                    WHEN starts_with(b.cover_source_url, 'https://') THEN b.cover_source_url
                  END AS cover_url,
                  EXISTS (SELECT 1 FROM reading_links l
                           WHERE l.user_id = e.user_id AND l.kind = 'entry'
                             AND l.local_id = e.id) AS hardcover_linked
             FROM reading_entries e
             JOIN public.kamille_api_books b ON b.id = e.book_id
            WHERE e.user_id = $1 AND e.deleted_at IS NULL
              AND ($2::text IS NULL OR e.status = $2)
              AND ($3::uuid IS NULL OR e.id = $3)
            ORDER BY e.updated_at DESC"#,
    )
    .bind(user)
    .bind(status)
    .bind(id)
    .bind(files::public_base())
    .fetch_all(pool)
    .await?;
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let mut sessions = sessions(pool, user, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let of_it = sessions.remove(&row.id).unwrap_or_default();
            row.with(of_it)
        })
        .collect())
}

/// The times that somebody read these books, by entry and in the order in which they were added.
pub(crate) async fn sessions(
    pool: &PgPool,
    user: &str,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Session>>, Error> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = record::<SessionRow>(
        "SELECT id, entry_id, started_on, finished_on, finish_precision, paused_on,
                progress_pages, progress_seconds, progress_percent::float8 AS progress_percent,
                edition_id, version
           FROM reading_sessions
          WHERE user_id = $1 AND entry_id = ANY($2) AND deleted_at IS NULL
          ORDER BY created_at",
    )
    .bind(user)
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut grouped = HashMap::<Uuid, Vec<Session>>::new();
    for row in rows {
        grouped.entry(row.entry_id).or_default().push(row.into());
    }
    Ok(grouped)
}
