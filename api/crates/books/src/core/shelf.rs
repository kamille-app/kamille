//! A book on the shelf in the app, and which page of them a request asks for.
use crate::core::entries::Session;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::NaiveDate;
use kamille_shared::{
    pagination::{is_timestamp, param},
    text::picture_id,
};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::{fmt::Write, sync::LazyLock};
use uuid::Uuid;

/// A book on the shelf of somebody.
pub(crate) struct Book {
    pub entry_id: Uuid,
    pub hardcover_book_id: i32,
    pub title: String,
    pub subtitle: Option<String>,
    pub authors: Vec<String>,
    pub series_name: Option<String>,
    pub series_position: Option<String>,
    pub year: Option<i32>,
    pub page_count: Option<i32>,
    pub audio_seconds: Option<i32>,
    pub isbn_13: Option<String>,
    pub hardcover_slug: Option<String>,
    pub cover_url: Option<String>,
    pub status: String,
    pub rating: Option<f64>,
    pub review: Option<String>,
    pub review_has_spoilers: bool,
    pub private_notes: Option<String>,
    pub owned: bool,
    pub visibility: String,
    pub synced: bool,
    pub added: String,
    pub version: i32,
    /// Where a page that begins after this one goes on. Only a list has them.
    pub keys: Vec<String>,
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

    /// As the app gets it.
    pub(crate) fn present(&self, sessions: &[Session]) -> Value {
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
}

/// The number of a book at Hardcover, as an address has it.
pub(crate) fn catalog_id(raw: &str) -> Option<i32> {
    raw.parse::<i32>()
        .ok()
        .filter(|&n| n > 0 && n.to_string() == raw)
}

pub(crate) fn encode(parts: &[String]) -> String {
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

/// Which books a request asks for.
pub(crate) struct Page<'a> {
    pub sort: &'a str,
    pub statuses: Vec<&'a str>,
    pub after: Option<Vec<String>>,
    pub limit: usize,
}

/// What is wrong with the request, if it cannot be understood.
pub(crate) fn page(params: &[(String, String)]) -> Result<Page<'_>, Vec<Value>> {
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
