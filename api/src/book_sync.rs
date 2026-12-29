//! Mobile Hardcover history. The database view never returns provider errors
//! or raw stats. Keep their interpretation with the original presenter.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{NaiveDateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
    ApiError, User,
    database::PREPARE,
    pagination::{invalid, param},
};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/books/syncs", get(history))
}

type Cursor = (NaiveDateTime, Uuid);
const TIME: &str = "%Y-%m-%dT%H:%M:%S%.6f";

fn encode((time, id): Cursor) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}|{id}", time.format(TIME)))
}

fn decode(raw: &str) -> Option<Cursor> {
    // 26 timestamp bytes, one separator and 36 UUID bytes. Buffer.from
    // also ignores one dangling base64 digit after the last complete group.
    if !(84..=85).contains(&raw.len())
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(&raw[..84]).ok()?;
    let (time, id) = std::str::from_utf8(&bytes).ok()?.split_once('|')?;
    let date = NaiveDateTime::parse_from_str(time, TIME).ok()?;
    if time != date.format(TIME).to_string()
        || time.starts_with("0000")
        || time.contains(":60.")
        || id.len() != 36
    {
        return None;
    }
    Some((date, Uuid::parse_str(id).ok()?))
}

#[derive(FromRow)]
struct Run {
    id: Uuid,
    started_at: NaiveDateTime,
    finished_at: Option<NaiveDateTime>,
    status: String,
    changes: Option<Value>,
    needs_bun: bool,
}

fn iso(time: NaiveDateTime) -> String {
    time.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn number(n: u64) -> String {
    match n {
        1_000_000 => "1,000,000".to_owned(),
        1000.. => format!("{},{:03}", n / 1000, n % 1000),
        _ => n.to_string(),
    }
}

// Only the first verb per kind names the object, independently for each list.
fn describe(entries: &Value) -> Option<(Option<String>, Option<String>)> {
    let mut changes = Vec::new();
    let mut problems = Vec::new();
    let mut seen = Vec::new();
    for entry in entries.as_array()? {
        let kind = entry["kind"].as_str()?;
        if seen.contains(&kind) {
            return None;
        }
        seen.push(kind);
        let label = match kind {
            "book" => "book",
            "reading_session" => "reading session",
            "change" => "change",
            _ => return None,
        };
        let append = |list: &mut Vec<String>, fields: &[(&str, &str)]| {
            let mut first = true;
            for &(key, verb) in fields {
                let Some(count) = entry.get(key) else {
                    continue;
                };
                let n = count.as_u64()?;
                if n == 0 {
                    continue;
                }
                let value = number(n);
                let plural = if n == 1 { "" } else { "s" };
                list.push(if first {
                    format!("{value} {label}{plural} {verb}")
                } else {
                    format!("{value} {verb}")
                });
                first = false;
            }
            Some(())
        };
        append(
            &mut changes,
            &[
                ("added", "added"),
                ("updated", "updated"),
                ("removed", "removed"),
                ("sent", "sent to Hardcover"),
            ],
        )?;
        append(
            &mut problems,
            &[
                ("failed", "couldn't be imported"),
                ("sendFailed", "couldn't be sent to Hardcover"),
            ],
        )?;
    }
    let words = |phrases: Vec<String>| (!phrases.is_empty()).then(|| phrases.join(", "));
    Some((words(changes), words(problems)))
}

impl Run {
    fn present(&self, now: i64) -> Option<(Value, bool)> {
        if self.needs_bun {
            return None;
        }
        let stale = self.status == "running"
            && now - self.started_at.and_utc().timestamp_millis() > 15 * 60_000;
        let status = if stale {
            "failed"
        } else {
            self.status.as_str()
        };
        let (changes, problems) = if status == "running" {
            (None, None)
        } else {
            describe(self.changes.as_ref()?)?
        };
        let error = match status {
            "failed" if stale => {
                Some("The sync was interrupted. Kamille tries again on the next sync.")
            }
            "failed" => Some("The sync failed. Kamille tries again on the next sync."),
            _ => None,
        };
        let keep = status != "done" || changes.is_some() || problems.is_some();
        Some((
            json!({
                "id":self.id, "startedAt":iso(self.started_at), "finishedAt":self.finished_at.map(iso),
                "status":status, "changes":changes, "problems":problems, "error":error,
            }),
            keep,
        ))
    }
}

async fn history(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = vec![];
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let mut before = cursor.and_then(decode);
    if let Some(raw) = cursor
        && before.is_none()
    {
        // Date.parse can normalize some out-of-range dates that chrono rejects.
        if (84..=85).contains(&raw.len()) {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    let include = param(&params, "include").unwrap_or("changes");
    if !matches!(include, "changes" | "all") {
        issues.push(json!({"path":"include","message":"include must be one of changes, all"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };
    let limit = limit.min(50);
    let take = limit + 1;
    let all = include == "all";
    let now = Utc::now().timestamp_millis();
    let mut items = Vec::new();
    let mut last_kept = None;
    // The reference page reads at most five batches of candidates. During a
    // rolling deploy a run with no indexed totals can still have no changes.
    let mut next = None;
    'pages: for _ in 0..5 {
        // Page by ID first so the security-barrier view only validates the
        // selected summaries. Keep the partial index predicate and keyset
        // bound visible even in generic prepared plans.
        let mut query = QueryBuilder::<Postgres>::new(
            "WITH page AS (
                SELECT id FROM public.kamille_api_book_syncs WHERE user_id = ",
        );
        query.push_bind(&user.id);
        if !all {
            query.push(" AND is_candidate");
        }
        if let Some((time, id)) = before {
            query
                .push(" AND (started_at, id) < (")
                .push_bind(time)
                .push(", ")
                .push_bind(id)
                .push(")");
        }
        let rows = query
            .push(" ORDER BY started_at DESC, id DESC LIMIT ")
            .push_bind(take as i64)
            .push(
                ")
                SELECT id, started_at, finished_at, status, changes, needs_bun
                  FROM public.kamille_api_book_syncs
                 WHERE user_id = $1 AND id = ANY(ARRAY(SELECT id FROM page))
                 ORDER BY started_at DESC, id DESC",
            )
            .build_query_as::<Run>()
            .persistent(*PREPARE)
            .fetch_all(&pool)
            .await
            .map_err(ApiError::mobile)?;
        for row in &rows {
            before = Some((row.started_at, row.id));
            let Some((item, noteworthy)) = row.present(now) else {
                return Ok(StatusCode::NO_CONTENT.into_response());
            };
            if all || noteworthy {
                if items.len() == limit {
                    next = last_kept;
                    break 'pages;
                }
                items.push(item);
                last_kept = before;
            }
        }
        if rows.len() < take {
            next = None;
            break;
        }
        next = before;
    }
    Ok(Json(json!({"items":items,"nextCursor":next.map(encode)})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_keeps_six_digits_and_accepts_uppercase_uuids() {
        let text = "2026-03-22T14:00:02.123456|AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA";
        let pair = decode(&URL_SAFE_NO_PAD.encode(text)).unwrap();
        let canonical = "2026-03-22T14:00:02.123456|aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
        assert_eq!(encode(pair), URL_SAFE_NO_PAD.encode(canonical));
        assert!(decode("wrong").is_none());
    }

    #[test]
    fn combines_verbs_per_kind_and_uses_separate_problem_labels() {
        let counts = json!([
            {"kind":"book","added":1001,"sent":1,"failed":1,"sendFailed":2},
            {"kind":"reading_session","removed":1},
        ]);
        assert_eq!(
            describe(&counts),
            Some((
                Some("1,001 books added, 1 sent to Hardcover, 1 reading session removed".into()),
                Some("1 book couldn't be imported, 2 couldn't be sent to Hardcover".into())
            ))
        );
    }
}
