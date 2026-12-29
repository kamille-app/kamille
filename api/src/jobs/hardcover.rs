//! Public metadata only. No reading entries, linked account tokens or
//! provider response bodies are ever sent to BullMQ or written to logs.
pub(super) mod account;
pub(super) mod imports;
pub(super) mod interactive;
pub(super) mod library;
use reqwest::{Client, header::HeaderMap};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

pub(super) fn token() -> Option<String> {
    let raw = std::env::var("HARDCOVER_CATALOG_TOKEN").ok()?;
    let value = raw.trim();
    let value = match value.split_once(char::is_whitespace) {
        Some((prefix, token)) if prefix.eq_ignore_ascii_case("bearer") => token.trim(),
        _ => value,
    };
    (!value.is_empty()).then(|| value.to_owned())
}

fn integer(raw: &str) -> Option<u64> {
    if raw.len() > 10 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

fn daily(raw: &str) -> Option<HashMap<String, u64>> {
    if raw.len() > 4096 {
        return None;
    }
    let mut buckets = raw.split(',').filter_map(|entry| {
        let (name, fields) = entry.split_once(';')?;
        matches!(
            name.trim().to_ascii_lowercase().as_str(),
            "daily" | "\"daily\""
        )
        .then_some(fields)
    });
    let fields = buckets.next()?;
    if buckets.next().is_some() {
        return None;
    }
    let mut result = HashMap::new();
    for item in fields.split(';') {
        let (key, value) = item.split_once('=')?;
        let key = key.trim().to_ascii_lowercase();
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphabetic())
            || result.insert(key, integer(value.trim())?).is_some()
        {
            return None;
        }
    }
    Some(result)
}

fn spare(h: &HeaderMap) -> Option<i32> {
    let header = |key: &str| h.get(key)?.to_str().ok();
    let policy = header("ratelimit-policy")
        .and_then(daily)
        .unwrap_or_default();
    let state = header("ratelimit").and_then(daily).unwrap_or_default();
    let (limit, left) = if let (Some(q), Some(r)) = (policy.get("q"), state.get("r")) {
        if policy.get("w").is_some_and(|w| *w != 86400)
            || state.get("t").is_some_and(|t| *t > 86400)
        {
            return None;
        }
        (*q, *r)
    } else {
        (
            integer(header("x-ratelimit-daily-limit")?)?,
            integer(header("x-ratelimit-daily-remaining")?)?,
        )
    };
    if limit == 0 || limit > i32::MAX as u64 || left > limit {
        return None;
    }
    Some(left.saturating_sub(limit.div_ceil(5)) as i32)
}

fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}
fn number(v: &Value) -> Option<i64> {
    if let Some(s) = v.as_str() {
        return s
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse().ok())
            .flatten();
    }
    super::book_cache::integer(v)
}
fn facts(b: &Value) -> Option<Value> {
    let id = i32::try_from(number(&b["id"])?).ok().filter(|n| *n > 0)?;
    let mut authors = Vec::new();
    let mut others = Vec::new();
    for c in b["contributions"].as_array().into_iter().flatten().take(30) {
        let Some(name) = text(&c["author"]["name"]) else {
            continue;
        };
        let list = if text(&c["contribution"]).is_none_or(|s| s.eq_ignore_ascii_case("author")) {
            &mut authors
        } else {
            &mut others
        };
        if !list.contains(&name) {
            list.push(name)
        }
    }
    let physical = &b["default_physical_edition"];
    let series = &b["featured_book_series"];
    let position = text(&series["details"])
        .map(str::to_owned)
        .or_else(|| series["position"].as_f64().map(|v| v.to_string()));
    let cover = [
        &b["default_cover_edition"]["image"],
        &b["cached_image"],
        &physical["image"],
    ]
    .into_iter()
    .find_map(|image| {
        let url = url::Url::parse(text(&image["url"])?).ok()?;
        matches!(url.scheme(), "http" | "https").then(|| url.to_string())
    });
    let count = |n: Option<i64>| n.filter(|v| (0..=i32::MAX as i64).contains(v));
    let edition = ["physical", "cover", "ebook", "audio"]
        .iter()
        .find_map(|name| number(&b[format!("default_{name}_edition_id")]));
    super::book_cache::facts(&json!({
        "id":id,"title":text(&b["title"])?,"subtitle":text(&b["subtitle"]),"slug":text(&b["slug"]),
        "authors":if authors.is_empty(){others}else{authors},"seriesName":text(&series["series"]["name"]),
        "seriesPosition":position,"coverUrl":cover,"defaultEditionId":count(edition),
        "isbn13":text(&physical["isbn_13"]),"isbn10":text(&physical["isbn_10"]),
        "pageCount":count(number(&physical["pages"]).or_else(||number(&b["pages"]))),
        "audioSeconds":count(number(&b["audio_seconds"]).or_else(||number(&physical["audio_seconds"]))),
        "releaseYear":number(&b["release_year"]).filter(|n|(1..=3000).contains(n))
    }))
}

fn matches(ticket: &Value, response: &Value) -> Option<Value> {
    if response["errors"].as_array().is_some_and(|a| !a.is_empty()) {
        return None;
    }
    let by_id = ticket["ids"].is_array();
    let rows = response["data"][if by_id { "books" } else { "editions" }].as_array()?;
    let mut result = serde_json::Map::new();
    let mut ambiguous = HashSet::new();
    for row in rows {
        let Some(book) = facts(if by_id { row } else { &row["book"] }) else {
            continue;
        };
        if by_id {
            let id = book["id"].to_string();
            if ticket["ids"].as_array()?.iter().any(|v| *v == book["id"]) {
                result.insert(id, book);
            }
        } else {
            for field in ["isbn_10", "isbn_13"] {
                let Some(isbn) = row[field].as_str() else {
                    continue;
                };
                if !ticket["isbns"].as_array()?.contains(&row[field]) {
                    continue;
                }
                if let Some(old) = result.insert(isbn.into(), book.clone())
                    && old["id"] != book["id"]
                {
                    ambiguous.insert(isbn);
                }
            }
        }
    }
    for k in ambiguous {
        result.remove(k);
    }
    Some(Value::Object(result))
}

fn request(ticket: &Value) -> Option<Value> {
    let (query, variables) = if let Some(ids) = ticket["ids"].as_array() {
        (include_str!("books.graphql"), json!({"ids":ids}))
    } else {
        let batch = ticket["isbns"].as_array()?;
        let filtered = |len| {
            batch
                .iter()
                .filter_map(Value::as_str)
                .filter(|v| v.len() == len)
                .collect::<Vec<_>>()
        };
        (
            include_str!("editions.graphql"),
            json!({"isbn13":filtered(13),"isbn10":filtered(10)}),
        )
    };
    Some(json!({"query":query,"variables":variables}))
}
struct Outcome {
    data: Option<Value>,
    spare: Option<i32>,
    cooldown: i32,
    refused: bool,
}
pub(super) fn cooldown(status: u16, retry: Option<&str>) -> i32 {
    let seconds = retry
        .and_then(|s| {
            s.parse::<u64>().ok().or_else(|| {
                let date = chrono::DateTime::parse_from_rfc2822(s).ok()?;
                u64::try_from(date.timestamp() - chrono::Utc::now().timestamp()).ok()
            })
        })
        .unwrap_or(0);
    let floor = match status {
        401 | 403 => 21600,
        429 => 1800,
        _ => 300,
    };
    seconds.clamp(floor, 2592000) as i32
}

async fn fetch(ticket: &Value, token: &str, out: &mut Outcome) -> Option<()> {
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .user_agent("Kamille/1.0")
        .build()
        .ok()?;
    let mut reply = client
        .post("https://api.hardcover.app/v1/graphql")
        .bearer_auth(token)
        .header("accept", "application/json")
        .json(&request(ticket)?)
        .send()
        .await
        .ok()?;
    out.spare = spare(reply.headers());
    let status = reply.status().as_u16();
    out.refused = matches!(status, 401 | 403 | 429);
    out.cooldown = cooldown(
        status,
        reply
            .headers()
            .get("retry-after")
            .and_then(|h| h.to_str().ok()),
    );
    if !reply.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let body: Value = serde_json::from_slice(&bytes).ok()?;
    out.data = Some(matches(ticket, &body)?);
    out.cooldown = 0;
    Some(())
}

pub(super) async fn run(db: &PgPool, daily: i32, token: &str) -> Result<Value, ()> {
    let ticket = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_worker_catalog_claim('hardcover',$1)",
    )
    .bind(daily)
    .fetch_one(db)
    .await
    .map_err(|_| ())?;
    if ticket.is_string() {
        return Ok(ticket);
    }
    let turn = ticket["turn"]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or(())?;
    let mut out = Outcome {
        data: None,
        spare: None,
        cooldown: 300,
        refused: false,
    };
    fetch(&ticket, token, &mut out).await;
    let mut tx = db.begin().await.map_err(|_| ())?;
    let changed =
        sqlx::query_scalar::<_, i32>("SELECT public.kamille_worker_catalog_books($1,$2,$3)")
            .bind(ticket)
            .bind(out.data)
            .bind(out.refused)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ())?;
    let current = sqlx::query_scalar::<_, bool>(
        "SELECT public.kamille_worker_catalog_finish('hardcover',$1,$2,$3)",
    )
    .bind(turn)
    .bind(out.cooldown)
    .bind(out.spare)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| ())?;
    tx.commit().await.map_err(|_| ())?;
    tracing::info!(
        turn,
        current,
        changed,
        paused = out.cooldown > 0,
        "Hardcover catalogue batch"
    );
    Ok(if out.cooldown > 0 {
        json!("paused")
    } else {
        json!(changed)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unambiguous_requested_only() {
        let ticket = json!({"isbns":["0123456789","1111111111","9876543210"]});
        let page = json!({"data":{"editions":[
         {"isbn_10":"0123456789","book":{"id":"8","title":"Book","release_year":3300,"contributions":[{"author":{"name":"Editor"},"contribution":"editor"},{"author":{"name":"Author"}}]}},
         {"isbn_10":"1111111111","book":{"id":1,"title":"A"}},
         {"isbn_10":"1111111111","book":{"id":2,"title":"B"}},
         {"isbn_10":"9876543210","book":{"id":0,"title":"C"}},
         {"isbn_10":"0000000000","book":{"id":4,"title":"Other"}}
        ]}});
        let books = matches(&ticket, &page).unwrap();
        assert_eq!(books.as_object().unwrap().len(), 1);
        assert_eq!(books["0123456789"]["authors"], json!(["Author"]));
        assert!(books["0123456789"]["releaseYear"].is_null());
        assert_eq!(
            request(&ticket).unwrap()["variables"]["isbn10"],
            ticket["isbns"]
        );
        assert!(matches(&ticket, &json!({"errors":[{}],"data":{"editions":[]}})).is_none());
    }
    #[test]
    fn reserve_and_backoff() {
        let mut h = HeaderMap::new();
        h.insert(
            "ratelimit-policy",
            "burst;q=10, \"daily\";q=501;w=86400".parse().unwrap(),
        );
        h.insert("ratelimit", "daily;r=102".parse().unwrap());
        assert_eq!(spare(&h), Some(1));
        h.insert("ratelimit", "daily;r=80".parse().unwrap());
        assert_eq!(spare(&h), Some(0));
        h.insert("ratelimit", "daily;r=80;r=30".parse().unwrap());
        assert_eq!(spare(&h), None);
        assert_eq!(cooldown(429, Some("2000")), 2000);
        assert_eq!(cooldown(403, None), 21600);
        assert_eq!(cooldown(500, Some("90000000")), 2592000);
    }
}
