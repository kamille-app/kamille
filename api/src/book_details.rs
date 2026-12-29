//! The direct API signs registry covers as the authenticated reader. The
//! private comparison listener keeps its original unsigned handoff contract.
use std::{fmt::Write, sync::LazyLock};

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::NaiveDate;
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    mobile::not_found,
    pagination::{invalid, is_timestamp, param},
    reading::{Session, load_sessions, public_cover_base},
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/books", get(books))
        .route("/api/v1/books/{id}", get(book))
}

#[derive(FromRow)]
struct Book {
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
    cover_ready: bool,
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

pub(crate) fn picture_id(url: &str) -> String {
    static IMAGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"/t/p/[A-Za-z0-9_]+/([^/?]+)$").unwrap());
    static FILE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"/api/files/([0-9a-f-]{36})/view").unwrap());
    if let Some(found) = IMAGE.captures(url).or_else(|| FILE.captures(url)) {
        return found[1].to_owned();
    }
    format!("{:x}", Sha256::digest(url.as_bytes()))[..32].to_owned()
}

fn hardcover_url(slug: &str) -> String {
    if slug.is_empty() {
        return String::new();
    }
    // encodeURIComponent escapes UTF-8 bytes and leaves these marks alone.
    let mut url = String::from("https://hardcover.app/books/");
    for byte in slug.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            url.push(byte as char);
        } else {
            write!(url, "%{byte:02X}").unwrap();
        }
    }
    url
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Read {
    id: Uuid,
    started_on: Option<NaiveDate>,
    finished_on: Option<NaiveDate>,
    finished_on_precision: Option<&'static str>,
    paused_on: Option<NaiveDate>,
    current_page: Option<i32>,
    current_seconds: Option<i32>,
    progress_percent: Option<i32>,
    version: i32,
}

fn progress(
    page: Option<i32>,
    pages: Option<i32>,
    percent: Option<f64>,
    seconds: Option<i32>,
    duration: Option<i32>,
) -> Option<i32> {
    let seconds = seconds.filter(|&s| s != 0);
    let value = if let Some((page, pages)) = page.zip(pages.filter(|&n| n != 0)) {
        page as f64 / pages as f64 * 100.0
    } else if let Some(percent) = percent {
        percent
    } else if let Some((seconds, duration)) = seconds.zip(duration.filter(|&n| n != 0)) {
        seconds as f64 / duration as f64 * 100.0
    } else {
        return (page.is_none() && seconds.is_none()).then_some(0);
    };
    Some(value.round().min(100.0) as i32)
}

impl Book {
    fn read(&self, session: &Session) -> Read {
        let open = session.finished_on.is_none();
        Read {
            id: session.id,
            started_on: session.started_on,
            finished_on: session.finished_on,
            finished_on_precision: session.finished_on.map(|_| match session.finish_precision {
                Some(2) => "month",
                Some(3) => "year",
                _ => "day",
            }),
            paused_on: session.paused_on.filter(|_| open),
            current_page: session.progress_pages.filter(|_| open),
            current_seconds: session.progress_seconds.filter(|_| open),
            progress_percent: if open {
                progress(
                    session.progress_pages,
                    self.page_count,
                    session.progress_percent,
                    session.progress_seconds,
                    self.audio_seconds,
                )
            } else {
                Some(100)
            },
            version: session.version,
        }
    }

    fn present(&self, sessions: &[Session]) -> Value {
        let reads: Vec<_> = sessions.iter().map(|s| self.read(s)).collect();
        let finished = self.status == "read";
        let open = reads.iter().find(|r| !finished && r.finished_on.is_none());
        // As in bookFields, the later session wins on equal finish dates.
        let last = reads.iter().max_by_key(|r| r.finished_on);
        let series = self
            .series_name
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|name| json!({"name": name, "position": self.series_position}));
        json!({
            "id": self.hardcover_book_id.to_string(),
            "title": self.title, "subtitle": self.subtitle, "authors": self.authors,
            "series": series, "year": self.year, "pageCount": self.page_count,
            "audioSeconds": self.audio_seconds, "isbn13": self.isbn_13,
            "coverUrl": self.cover_url, "coverId": self.cover_url.as_deref().map(picture_id),
            "hardcoverUrl": self.hardcover_slug.as_deref().map(hardcover_url),
            "status": if self.status == "currently_reading" { "reading" } else { &self.status },
            "progressPercent": if finished { Some(100) } else { open.and_then(|r| r.progress_percent) },
            "currentPage": open.and_then(|r| r.current_page),
            "currentSeconds": open.and_then(|r| r.current_seconds),
            "lastFinishedOn": last.and_then(|r| r.finished_on),
            "lastFinishedOnPrecision": last.and_then(|r| r.finished_on_precision),
            "rating": self.rating, "review": self.review, "reviewHasSpoilers": self.review_has_spoilers,
            "privateNotes": self.private_notes, "isOwned": self.owned,
            "visibility": if self.visibility == "followers" { "friends" } else { &self.visibility },
            "isSyncedWithHardcover": self.synced, "addedAt": self.added,
            "version": self.version, "reads": reads
        })
    }

    fn needs_signing(&self) -> bool {
        self.cover_ready
            && self
                .cover_url
                .as_deref()
                .is_none_or(|url| url.starts_with("/api/files/"))
    }
}

fn catalog_id(raw: &str) -> Option<i32> {
    raw.parse::<i32>()
        .ok()
        .filter(|&n| n > 0 && n.to_string() == raw)
}

pub(crate) async fn book(
    #[cfg(feature = "native-auth")] direct: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(id) = catalog_id(&raw) else {
        return Ok(not_found("Book not found."));
    };
    // Ignored books are hidden from lists but still addressable by their owner.
    let row = sqlx::query_as::<_, Book>(&format!(
        "SELECT shelf.*, ARRAY[]::text[] AS keys FROM ({SHELF} AND b.hardcover_book_id = $3) shelf"
    ))
    .bind(&user.id)
    .bind(public_cover_base())
    .bind(id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let Some(row) = row else {
        return Ok(not_found("Book not found."));
    };
    #[cfg(feature = "native-auth")]
    let private = direct.is_none();
    #[cfg(not(feature = "native-auth"))]
    let private = true;
    if private && row.needs_signing() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let sessions = load_sessions(&pool, &user.id, &[row.entry_id])
        .await
        .map_err(ApiError::mobile)?;
    let item = row.present(sessions.get(&row.entry_id).map_or(&[], Vec::as_slice));
    #[cfg(feature = "native-auth")]
    let item = if let Some(Extension(writer)) = direct {
        let mut item = item;
        crate::public::book_cover(&writer, &user.id, &mut item).await;
        item
    } else {
        item
    };
    Ok(Json(item).into_response())
}

fn encode(parts: &[String]) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(parts).unwrap())
}

fn cursor(raw: &str) -> Option<Vec<String>> {
    let parts: Vec<String> = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
    let [list, sort, keys @ .., id] = parts.as_slice() else {
        return None;
    };
    if list != "books" || Uuid::parse_str(id).ok()?.to_string() != *id || encode(&parts) != raw {
        return None;
    }
    let valid = match (sort.as_str(), keys) {
        ("updated" | "added", [time]) => is_timestamp(time),
        ("title", [title]) => !title.contains('\0'),
        ("finished", [day, time]) => {
            static DAY: LazyLock<Regex> = LazyLock::new(|| {
                Regex::new(r"^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$").unwrap()
            });
            DAY.is_match(day) && is_timestamp(time)
        }
        _ => false,
    };
    valid.then_some(parts)
}

struct Page<'a> {
    sort: &'a str,
    statuses: Vec<&'a str>,
    after: Option<Vec<String>>,
    limit: usize,
}

fn page(params: &[(String, String)]) -> Result<Page<'_>, Vec<Value>> {
    let mut issues = Vec::new();
    let raw = param(params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 100"}));
    }
    let raw_cursor = param(params, "cursor");
    let after = raw_cursor.and_then(cursor);
    if raw_cursor.is_some() && after.is_none() {
        issues.push(
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list"}),
        );
    }
    let mut statuses = Vec::new();
    if let Some(raw) = param(params, "status") {
        for status in raw.split(',') {
            let stored = match status {
                "reading" => "currently_reading",
                "want_to_read" | "paused" | "read" | "did_not_finish" => status,
                _ => {
                    issues.push(json!({"path": "status", "message": "status must be one or more of reading, want_to_read, read, paused, did_not_finish"}));
                    break;
                }
            };
            if !statuses.contains(&stored) {
                statuses.push(stored);
            }
        }
    }
    let default = if statuses == ["read"] {
        "finished"
    } else {
        "updated"
    };
    let sort = param(params, "sort").unwrap_or(default);
    if !matches!(sort, "updated" | "finished" | "added" | "title") {
        issues.push(json!({"path": "sort", "message": "sort must be one of updated, finished, added, title"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Err(issues);
    };
    if after.as_ref().is_some_and(|parts| parts[1] != sort) {
        return Err(vec![
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list and sort"}),
        ]);
    }
    Ok(Page {
        sort,
        statuses,
        after,
        limit,
    })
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shelf {
    items: Vec<Value>,
    next_cursor: Option<String>,
}

async fn books(
    #[cfg(feature = "native-auth")] direct: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let page = match page(&params) {
        Ok(page) => page,
        Err(issues) => return Ok(invalid(issues)),
    };
    let mut rows = sqlx::query_as::<_, Book>(&list_sql(page.sort))
        .bind(&user.id)
        .bind(public_cover_base())
        .bind(page.statuses)
        .bind(page.after.as_ref().map(|parts| &parts[2..]))
        .bind(page.sort)
        .bind(page.limit as i64 + 1)
        .persistent(*crate::database::PREPARE)
        .fetch_all(&pool)
        .await
        .map_err(ApiError::mobile)?;
    let next_cursor = (rows.len() > page.limit).then(|| encode(&rows[page.limit - 1].keys));
    rows.truncate(page.limit);
    #[cfg(feature = "native-auth")]
    let private = direct.is_none();
    #[cfg(not(feature = "native-auth"))]
    let private = true;
    if private && rows.iter().any(Book::needs_signing) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let ids: Vec<_> = rows.iter().map(|row| row.entry_id).collect();
    let sessions = load_sessions(&pool, &user.id, &ids)
        .await
        .map_err(ApiError::mobile)?;
    let items: Vec<_> = rows
        .iter()
        .map(|row| row.present(sessions.get(&row.entry_id).map_or(&[], Vec::as_slice)))
        .collect();
    #[cfg(feature = "native-auth")]
    let items = if let Some(Extension(writer)) = direct {
        let mut items = items;
        for item in &mut items {
            crate::public::book_cover(&writer, &user.id, item).await;
        }
        items
    } else {
        items
    };
    Ok(Json(Shelf { items, next_cursor }).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_canonical_positive_catalog_ids() {
        assert_eq!(catalog_id("2147483647"), Some(i32::MAX));
        for raw in [
            "",
            "0",
            "-1",
            "+1",
            "01",
            " 1",
            "1.0",
            "2147483648",
            "１",
            "search",
        ] {
            assert_eq!(catalog_id(raw), None);
        }
    }

    #[test]
    fn pages_then_percent_then_audio_with_unknown_totals() {
        assert_eq!(
            progress(Some(1), Some(8), Some(45.0), Some(2), Some(3)),
            Some(13)
        );
        assert_eq!(
            progress(Some(1), Some(0), Some(42.5), Some(2), Some(3)),
            Some(43)
        );
        assert_eq!(progress(None, None, None, Some(2), Some(3)), Some(67));
        assert_eq!(progress(None, None, None, Some(0), None), Some(0));
        assert_eq!(progress(None, None, None, Some(12), None), None);
        assert_eq!(progress(Some(0), None, None, None, None), None);
        assert_eq!(progress(Some(11), Some(10), None, None, None), Some(100));
    }

    #[test]
    fn public_cover_ids_and_slug_encoding_match_mobile() {
        assert_eq!(
            picture_id("https://example.test/cover"),
            "a5faedaaf5b0fb3ff4ee57a48769e08d"
        );
        assert_eq!(picture_id("https://example.test/t/p/w123/a.jpg"), "a.jpg");
        assert_eq!(
            hardcover_url("a/b & 春!"),
            "https://hardcover.app/books/a%2Fb%20%26%20%E6%98%A5!"
        );
    }

    #[test]
    fn cursor_is_canonical_and_bound_to_the_selected_sort() {
        let keys = [
            "books",
            "finished",
            "0001-01-01",
            "2026-03-01 12:34:56.789012",
            "abcdef01-2345-6789-abcd-ef0123456789",
        ]
        .map(String::from);
        let raw = encode(&keys);
        assert_eq!(cursor(&raw).unwrap(), keys);
        assert!(cursor(&format!("{raw}=")).is_none());
        let mut params = vec![("cursor".to_owned(), raw)];
        assert!(page(&params).is_err());
        params.push(("status".to_owned(), "read,read".to_owned()));
        assert_eq!(page(&params).unwrap().sort, "finished");
        for (i, bad) in [
            (0, "titles"),
            (2, "2026-13-02"),
            (3, "invalid"),
            (4, "ABCDEF01-2345-6789-abcd-ef0123456789"),
        ] {
            let mut invalid = keys.clone();
            invalid[i] = bad.to_owned();
            assert!(cursor(&encode(&invalid)).is_none());
        }
    }
}
