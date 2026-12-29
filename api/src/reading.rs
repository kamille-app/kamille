//! Owner-only web shelf reads. Set S3_PUBLIC_BASE_URL to the web service's
//! public CDN base, or leave it unset on both to use /api/files/{id}/view.
//! No storage credentials or requests to Hardcover are required.
use std::{collections::HashMap, env};

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDate;
use serde::Serialize;
use serde_json::json;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{ApiError, User, parse_uuid};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/reading/entries", get(entries))
        .route("/api/reading/entries/{id}", get(entry))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Book {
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

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Session {
    pub(crate) id: Uuid,
    entry_id: Uuid,
    pub(crate) started_on: Option<NaiveDate>,
    pub(crate) finished_on: Option<NaiveDate>,
    pub(crate) finish_precision: Option<i16>,
    pub(crate) paused_on: Option<NaiveDate>,
    pub(crate) progress_pages: Option<i32>,
    pub(crate) progress_seconds: Option<i32>,
    pub(crate) progress_percent: Option<f64>,
    edition_id: Option<i32>,
    pub(crate) version: i32,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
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
    book: Book,
    #[sqlx(skip)]
    sessions: Vec<Session>,
    hardcover_linked: bool,
}

#[derive(Serialize)]
struct Shelf {
    entries: Vec<Entry>,
}

#[derive(Serialize)]
pub(crate) struct Detail {
    entry: Entry,
}

pub(crate) fn public_cover_base() -> Option<String> {
    let mut base = env::var("S3_PUBLIC_BASE_URL")
        .ok()
        .filter(|s| !s.is_empty())?;
    if base.ends_with('/') {
        base.pop();
    }
    Some(base)
}

// Batch the sessions separately so each book and its potentially long review
// or notes travels over the database connection only once.
async fn load(
    pool: &PgPool,
    user_id: &str,
    status: Option<&str>,
    id: Option<Uuid>,
) -> Result<Vec<Entry>, sqlx::Error> {
    let mut entries = sqlx::query_as::<_, Entry>(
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
    .bind(user_id)
    .bind(status)
    .bind(id)
    .bind(public_cover_base())
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await?;
    let ids: Vec<_> = entries.iter().map(|row| row.id).collect();
    let mut grouped = load_sessions(pool, user_id, &ids).await?;
    for entry in &mut entries {
        entry.sessions = grouped.remove(&entry.id).unwrap_or_default();
    }
    Ok(entries)
}

pub(crate) async fn load_sessions(
    pool: &PgPool,
    user_id: &str,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Session>>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let sessions = sqlx::query_as::<_, Session>(
        "SELECT id, entry_id, started_on, finished_on, finish_precision, paused_on,
                progress_pages, progress_seconds, progress_percent::float8 AS progress_percent,
                edition_id, version
           FROM reading_sessions
          WHERE user_id = $1 AND entry_id = ANY($2) AND deleted_at IS NULL
          ORDER BY created_at",
    )
    .bind(user_id)
    .bind(ids)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await?;
    let mut grouped = HashMap::<Uuid, Vec<Session>>::new();
    for session in sessions {
        grouped.entry(session.entry_id).or_default().push(session);
    }
    Ok(grouped)
}

async fn entries(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let status = params
        .iter()
        .find(|(k, _)| k == "status")
        .map(|(_, v)| v.as_str());
    let status = match status {
        None | Some("") => None,
        Some(
            "currently_reading" | "did_not_finish" | "ignored" | "paused" | "read" | "want_to_read",
        ) => status,
        _ => {
            // Preserve the ArkType field error without echoing untrusted text.
            let message = r#"must be "currently_reading", "did_not_finish", "ignored", "paused", "read" or "want_to_read""#;
            let body = json!({
                "error": "Invalid request payload",
                "details": { "formErrors": [], "fieldErrors": { "status": [message] } }
            });
            return Ok((StatusCode::BAD_REQUEST, Json(body)).into_response());
        }
    };
    let entries = load(&pool, &user.id, status, None)
        .await
        .map_err(|e| ApiError::database(e, "Failed to list books"))?;
    Ok(Json(Shelf { entries }).into_response())
}

pub(crate) async fn entry(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Json<Detail>, ApiError> {
    let missing = || ApiError::not_found("Book not found");
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    let entry = load(&pool, &user.id, None, Some(id))
        .await
        .map_err(|e| ApiError::database(e, "Failed to load book"))?
        .pop()
        .ok_or_else(missing)?;
    Ok(Json(Detail { entry }))
}
