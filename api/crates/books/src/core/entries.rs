//! An entry of the shelf as the website shows it, and the times that somebody read the book.
use chrono::NaiveDate;
use serde::Serialize;
use uuid::Uuid;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Book {
    pub id: Uuid,
    pub hardcover_book_id: i32,
    pub title: String,
    pub subtitle: Option<String>,
    pub authors: Vec<String>,
    pub series_name: Option<String>,
    pub series_position: Option<String>,
    pub page_count: Option<i32>,
    pub audio_seconds: Option<i32>,
    pub isbn13: Option<String>,
    pub isbn10: Option<String>,
    pub year: Option<i32>,
    pub slug: Option<String>,
    pub cover_file_id: Option<Uuid>,
    pub cover_source_url: Option<String>,
    pub default_edition_id: Option<i32>,
    pub cover_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Session {
    pub id: Uuid,
    pub entry_id: Uuid,
    pub started_on: Option<NaiveDate>,
    pub finished_on: Option<NaiveDate>,
    pub finish_precision: Option<i16>,
    pub paused_on: Option<NaiveDate>,
    pub progress_pages: Option<i32>,
    pub progress_seconds: Option<i32>,
    pub progress_percent: Option<f64>,
    pub edition_id: Option<i32>,
    pub version: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry {
    pub id: Uuid,
    pub status: String,
    pub rating: Option<f64>,
    pub review: Option<String>,
    pub review_has_spoilers: bool,
    pub private_notes: Option<String>,
    pub owned: bool,
    pub visibility: String,
    pub added_at: String,
    pub version: i32,
    pub book: Book,
    pub sessions: Vec<Session>,
    pub hardcover_linked: bool,
}

/// The statuses that a request may ask for.
pub(crate) fn is_status(status: &str) -> bool {
    matches!(
        status,
        "currently_reading" | "did_not_finish" | "ignored" | "paused" | "read" | "want_to_read"
    )
}
