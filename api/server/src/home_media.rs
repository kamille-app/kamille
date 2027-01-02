//! Recent media is a read of the caller's shelves and the cached catalog.
//! The website's dashboard supplies its own Spotify projection.
use axum::{
    Extension, Json,
    extract::State,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{ApiError, User, database::PREPARE, picture_id};
use kamille_platform::{
    database::{self, Error},
    files,
};

pub(crate) async fn dashboard_with_music(
    pool: &PgPool,
    user: &str,
    music: Value,
) -> Result<Response, ApiError> {
    let (spotify, hardcover, synced_at): (bool, bool, Option<String>) = sqlx::query_as(
        r#"SELECT count(*) FILTER (WHERE provider_slug = 'spotify') > 0,
                  count(*) FILTER (WHERE provider_slug = 'hardcover') > 0,
                  to_char(max(last_synced_at), 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
             FROM public.kamille_api_dashboard_media WHERE user_id = $1"#,
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
    .map_err(|err| ApiError::database(err, "Could not load recent media."))?;
    let mut media = shelves(pool, user, hardcover, false).await;
    media["syncedAt"] = json!(synced_at);
    media["hardcover"] = json!(hardcover);
    media["music"] = if spotify { music } else { Value::Null };
    Ok(crate::web_json(media))
}

pub(crate) async fn home(
    Extension(writer): Extension<crate::public::Writer>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let hardcover = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM public.kamille_api_mobile_hardcover WHERE user_id = $1)",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let mut media = shelves(&pool, &user.id, hardcover, true).await;
    for shelf in ["reading", "finished"] {
        if let Some(items) = media
            .get_mut("books")
            .and_then(|books| books.get_mut(shelf))
            .and_then(Value::as_array_mut)
        {
            for item in items {
                files::book_cover(writer.0.as_ref(), &user.id, item).await;
            }
        }
    }
    Ok(Json(media).into_response())
}

// As in readShelves, a failure on one shelf leaves the other visible.
fn settle<T: Default>(result: Result<T, impl Into<Error>>) -> T {
    result.unwrap_or_else(|error| {
        if let Error::Database(error) = error.into() {
            database::log(&error);
        }
        T::default()
    })
}

async fn shelves(pool: &PgPool, owner: &str, hardcover: bool, mobile: bool) -> Value {
    let books = settle(books(pool, owner, hardcover).await);
    let books = books.map(|rows| {
        let mut reading = Vec::new();
        let mut finished = Vec::new();
        for row in rows {
            if row.reading {
                reading.push(row.present(mobile));
            } else {
                finished.push(row.present(mobile));
            }
        }
        json!({ "reading": reading, "finished": finished })
    });
    let watching = settle(kamille_watching::recent(pool, owner, mobile).await);
    json!({ "books": books, "watching": watching })
}

#[derive(FromRow)]
struct Book {
    id: Uuid,
    hardcover_book_id: i32,
    title: String,
    authors: Vec<String>,
    cover_url: Option<String>,
    reading: bool,
    page_count: Option<i32>,
    progress_pages: Option<i32>,
    progress_percent: Option<f64>,
    finished_on: Option<NaiveDate>,
    finish_precision: Option<i16>,
    rating: Option<f64>,
}

fn names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

impl Book {
    fn present(&self, mobile: bool) -> Value {
        let authors = names(self.authors.iter().map(String::as_str));
        let mut book = json!({
            "id": self.id, "title": self.title, "authors": authors, "coverUrl": self.cover_url
        });
        if mobile {
            book["id"] = json!(self.hardcover_book_id.to_string());
            book["coverId"] = json!(self.cover_url.as_deref().map(picture_id));
            if authors.is_empty() {
                book["authors"] = Value::Null;
            }
        }
        if self.reading {
            book["pageCount"] = json!(self.page_count);
            if mobile {
                let percent = match self.page_count {
                    Some(n) if n > 0 => self
                        .progress_pages
                        .map(|p| f64::from(p) / f64::from(n) * 100.0),
                    _ => self.progress_percent,
                };
                book["currentPage"] = json!(self.progress_pages);
                book["progressPercent"] =
                    json!(percent.map(|p| p.round().clamp(0.0, 100.0) as i32));
            } else {
                book["progressPages"] = json!(self.progress_pages);
                book["progressPercent"] = json!(self.progress_percent);
            }
        } else {
            book["finishedOn"] = json!(self.finished_on);
            book["rating"] = json!(self.rating);
            if mobile {
                book["finishedOnPrecision"] = json!(match self.finish_precision {
                    Some(2) => "month",
                    Some(3) => "year",
                    _ => "day",
                });
            } else {
                book["finishPrecision"] = json!(self.finish_precision);
            }
        }
        book
    }
}

async fn books(
    pool: &PgPool,
    owner: &str,
    hardcover: bool,
) -> Result<Option<Vec<Book>>, sqlx::Error> {
    if !hardcover {
        let has_shelf: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM reading_entries WHERE user_id = $1 AND deleted_at IS NULL)",
        )
        .bind(owner)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await?;
        if !has_shelf {
            return Ok(None);
        }
    }

    // Take the finish date and its precision from the same session, even
    // when there are multiple finishes on the same day.
    sqlx::query_as(
        r#"WITH shown AS (
            (SELECT e.id, e.book_id, e.updated_at, e.rating, true AS reading,
                    s.progress_pages, s.progress_percent, s.finished_on, s.finish_precision
               FROM reading_entries e
               LEFT JOIN reading_sessions s ON s.entry_id = e.id AND s.user_id = e.user_id
                    AND s.deleted_at IS NULL AND s.finished_on IS NULL
              WHERE e.user_id = $1 AND e.deleted_at IS NULL AND e.status = 'currently_reading'
              ORDER BY e.updated_at DESC LIMIT 2)
            UNION ALL
            (SELECT e.id, e.book_id, e.updated_at, e.rating, false, NULL, NULL,
                    s.finished_on, s.finish_precision
               FROM reading_entries e
               LEFT JOIN LATERAL (
                   SELECT finished_on, finish_precision FROM reading_sessions
                    WHERE entry_id = e.id AND user_id = e.user_id
                      AND deleted_at IS NULL AND finished_on IS NOT NULL
                    ORDER BY finished_on DESC, id DESC LIMIT 1
               ) s ON true
              WHERE e.user_id = $1 AND e.deleted_at IS NULL AND e.status = 'read'
              ORDER BY s.finished_on DESC NULLS LAST, e.updated_at DESC LIMIT 3)
        )
        SELECT e.id, b.hardcover_book_id, b.title, b.authors, e.reading, b.page_count,
               e.progress_pages, e.progress_percent::float8, e.finished_on,
               e.finish_precision, e.rating::float8,
               b.cover_ready AND (b.public_cover_key IS NULL OR $2::text IS NULL) AS needs_signing,
               CASE WHEN b.public_cover_key IS NOT NULL AND $2::text IS NOT NULL
                      THEN $2 || '/' || b.public_cover_key
                    WHEN b.cover_ready THEN '/api/files/' || b.cover_file_id::text || '/view'
                    WHEN starts_with(b.cover_source_url, 'https://') THEN b.cover_source_url
               END AS cover_url
          FROM shown e JOIN public.kamille_api_books b ON b.id = e.book_id
         ORDER BY e.finished_on DESC NULLS LAST, e.updated_at DESC"#,
    )
    .bind(owner)
    .bind(files::public_base())
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await
    .map(Some)
}
