//! Import preview pages. The reader sees only the projected preview fields.
//! The private adapter defers work that needs a writer to the public service.
use std::collections::HashMap;

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, types::Json as DbJson};
use uuid::Uuid;

use crate::{
    ApiError, User,
    book_details::picture_id,
    database::PREPARE,
    media_reads::Posters,
    mobile::not_found,
    pagination::{invalid, param},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/books/imports/{id}/rows", get(rows::<true>))
        .route("/api/v1/watching/imports/{id}/rows", get(rows::<false>))
}

fn encode(position: i32) -> String {
    URL_SAFE_NO_PAD.encode(json!(["import-rows", position.to_string()]).to_string())
}

fn cursor(raw: &str) -> Option<i32> {
    let [_, value]: [String; 2] =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
    let position = value.parse::<i32>().ok()?;
    ((0..=999_999_999).contains(&position) && encode(position) == raw).then_some(position)
}

struct Page<'a> {
    limit: usize,
    after: i32,
    state: Option<&'a str>,
}

fn page(params: &[(String, String)]) -> Result<Page<'_>, Vec<Value>> {
    let mut issues = Vec::new();
    let raw = param(params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path": "limit","message": "limit must be from 1 to 100"}));
    }
    let raw_cursor = param(params, "cursor");
    let after = raw_cursor.and_then(cursor);
    if raw_cursor.is_some() && after.is_none() {
        issues.push(
            json!({"path": "cursor","message": "cursor must be a nextCursor from this list"}),
        );
    }
    let state = param(params, "state");
    if !matches!(
        state,
        None | Some("new" | "already_added" | "needs_choice" | "left_out" | "unreadable")
    ) {
        issues.push(json!({"path": "state","message": "state must be one of new, already_added, needs_choice, left_out, unreadable"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Err(issues);
    };
    Ok(Page {
        limit,
        after: after.unwrap_or(-1),
        state,
    })
}

// Goodreads sweeps all accounts before even checking ownership. Only expose
// whether Bun has work to do, including for requests that would return 404.
pub(crate) const BOOK_STATUS: &str = r#"
    SELECT EXISTS (
        SELECT 1 FROM public.kamille_api_reading_imports
         WHERE (status = 'preview' AND updated_at < $3::timestamp - interval '24 hours')
            OR ((status = 'running' OR is_matching) AND updated_at < $3::timestamp - interval '30 minutes')
    ), (SELECT status = 'preview' AND is_matching IS NOT TRUE
          FROM public.kamille_api_reading_imports WHERE user_id = $1 AND id = $2)"#;

pub(crate) const FILM_STATUS: &str = r#"
    SELECT EXISTS (
        SELECT 1 FROM watching_imports
         WHERE user_id = $1 AND status IN ('matching', 'running')
           AND coalesce(progressed_at, status_entered_at) < $3::timestamp - interval '30 minutes'
    ), (SELECT status = 'preview' FROM watching_imports WHERE user_id = $1 AND id = $2)"#;

pub(crate) async fn rows<const BOOKS: bool>(
    #[cfg(feature = "native-auth")] direct: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let page = match page(&params) {
        Ok(page) => page,
        Err(issues) => return Ok(invalid(issues)),
    };
    let missing = || not_found("Import not found.");
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing());
    };
    let (cleanup, ready): (bool, Option<bool>) =
        sqlx::query_as(if BOOKS { BOOK_STATUS } else { FILM_STATUS })
            .bind(&user.id)
            .bind(id)
            .bind(chrono::Utc::now().naive_utc())
            .persistent(*PREPARE)
            .fetch_one(&pool)
            .await
            .map_err(ApiError::mobile)?;
    #[cfg(feature = "native-auth")]
    let writer = direct
        .and_then(|v| v.0.0)
        .filter(|_| crate::public::app_imports::enabled_for(BOOKS));
    #[cfg(not(feature = "native-auth"))]
    let writer: Option<PgPool> = None;
    #[cfg(feature = "native-auth")]
    if let Some(w) = &writer
        && (cleanup || ready == Some(false))
    {
        let state =
            match crate::public::app_imports::sweep(&pool, w, &user.id, BOOKS, Some(id)).await {
                Ok(v) => v,
                Err(err) => return Ok(err),
            };
        if state["isMatching"] == true || state["status"] == "matching" {
            return Ok(crate::public::app_imports::error("not_ready"));
        }
        if state["status"] != "preview" {
            return Ok(crate::public::app_imports::error("closed"));
        }
    }
    if writer.is_none() && (cleanup || ready == Some(false)) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if ready.is_none() {
        return Ok(missing());
    }
    if BOOKS {
        books(&pool, &user.id, id, page, writer.as_ref()).await
    } else {
        films(&pool, &user.id, id, page, writer.is_some()).await
    }
}

#[derive(FromRow)]
struct Book {
    position: i32,
    title: String,
    author: Option<String>,
    state: String,
    status: Option<String>,
    finished_on: Option<String>,
    rating: Option<f64>,
    has_review: bool,
    custom_shelf: Option<String>,
    invalid_reason: Option<String>,
    hardcover_book_id: Option<i32>,
    book_title: Option<String>,
    authors: Option<Vec<String>>,
    year: Option<i32>,
    stored_cover: bool,
    cover: Option<String>,
}

impl Book {
    fn present(self) -> Value {
        let matched = self.hardcover_book_id.map(|id| {
            let creator = self
                .authors
                .map(|names| names.join(", "))
                .or_else(|| self.author.clone())
                .filter(|s| !s.is_empty());
            json!({
                "id": id.to_string(), "title": self.book_title.as_ref().unwrap_or(&self.title),
                "creator": creator, "year": self.year, "kind": null,
                "imageUrl": self.cover, "imageId": self.cover.as_deref().map(picture_id)
            })
        });
        json!({
            "id": self.position.to_string(), "title": self.title, "creator": self.author,
            "year": null, "state": self.state, "status": self.status, "finishedOn": self.finished_on,
            "rating": self.rating, "hasReview": self.has_review, "watchCount": 0, "isFavorite": false,
            "otherShelf": self.custom_shelf, "problem": self.invalid_reason, "match": matched, "candidates": []
        })
    }
}

#[cfg(feature = "native-auth")]
pub(crate) async fn one(
    pool: &PgPool,
    writer: &PgPool,
    user: &str,
    id: Uuid,
    is_book: bool,
    pos: i32,
) -> Result<Response, ApiError> {
    let page = Page {
        limit: 1,
        after: pos - 1,
        state: None,
    };
    if is_book {
        books(pool, user, id, page, Some(writer)).await
    } else {
        films(pool, user, id, page, true).await
    }
}

async fn books(
    pool: &PgPool,
    user: &str,
    id: Uuid,
    page: Page<'_>,
    writer: Option<&PgPool>,
) -> Result<Response, ApiError> {
    let mut rows = sqlx::query_as::<_, Book>(
        r#"
        SELECT r.position, r.title, nullif(r.author, '') AS author, s.state,
               CASE WHEN r.status = 'currently_reading' THEN 'reading' ELSE r.status END AS status,
               r.finished_on, r.rating, r.has_review, r.custom_shelf, r.invalid_reason,
               r.hardcover_book_id, b.title AS book_title, b.authors, b.first_publication_year AS year,
               coalesce(b.cover_ready, false) AS stored_cover,
               CASE WHEN b.cover_ready THEN '/api/files/'||b.cover_file_id::text||'/view' WHEN starts_with(b.cover_source_url, 'https://') THEN b.cover_source_url END AS cover
          FROM public.kamille_api_reading_import_rows r
          JOIN (VALUES ('new','new'), ('already','already_added'), ('unmatched','needs_choice'),
                       ('invalid','unreadable')) s(kind,state) ON s.kind = r.kind
          LEFT JOIN public.kamille_api_books b ON b.hardcover_book_id = r.hardcover_book_id
         WHERE r.user_id = $1 AND r.import_id = $2 AND r.position > $3
           AND ($4::text IS NULL OR s.state = $4)
         ORDER BY r.position LIMIT $5"#,
    )
    .bind(user)
    .bind(id)
    .bind(page.after)
    .bind(page.state)
    .bind(page.limit as i64 + 1)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await
    .map_err(ApiError::mobile)?;
    if writer.is_none() && rows.iter().any(|row| row.stored_cover) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let next = (rows.len() > page.limit).then(|| encode(rows[page.limit - 1].position));
    rows.truncate(page.limit);
    let items: Vec<_> = rows.into_iter().map(Book::present).collect();
    #[cfg(feature = "native-auth")]
    let items = if let Some(writer) = writer {
        let mut items = items;
        let writer = crate::public::Writer(Some(writer.clone()));
        for row in &mut items {
            if let Some(path) = row["match"]["imageUrl"]
                .as_str()
                .filter(|s| s.starts_with("/api/files/"))
            {
                let mut file = json!({"coverUrl":path});
                crate::public::book_cover(&writer, user, &mut file).await;
                row["match"]["imageUrl"] = file["coverUrl"].take();
            }
        }
        items
    } else {
        items
    };
    Ok(Json(json!({"items": items,"nextCursor": next})).into_response())
}

#[derive(FromRow)]
struct Film {
    position: i32,
    name: String,
    year: Option<i32>,
    decision: Option<String>,
    title_id: Option<Uuid>,
    candidates: DbJson<Vec<Uuid>>,
    watch_count: i32,
    has_review: bool,
    liked: bool,
    watchlist: bool,
    rating: Option<i32>,
}

impl Film {
    fn present(mut self, titles: &HashMap<Uuid, Value>) -> Value {
        if let Some(id) = self.title_id
            && !self.candidates.contains(&id)
        {
            self.candidates.insert(0, id);
        }
        let candidates: Vec<_> = self
            .candidates
            .iter()
            .filter_map(|id| titles.get(id))
            .collect();
        let state = if self.decision.as_deref() == Some("skipped") {
            "left_out"
        } else if self.title_id.is_some() {
            "new"
        } else {
            "needs_choice"
        };
        let status = if self.watchlist && self.watch_count == 0 {
            "watchlist"
        } else {
            "watched"
        };
        json!({
            "id": self.position.to_string(), "title": self.name, "creator": null, "year": self.year,
            "state": state, "status": status, "finishedOn": null, "rating": self.rating.map(|n|f64::from(n) / 2.0),
            "hasReview": self.has_review, "watchCount": self.watch_count, "isFavorite": self.liked,
            "otherShelf": null, "problem": null, "match": self.title_id.and_then(|id|titles.get(&id)),
            "candidates": candidates
        })
    }
}

#[derive(FromRow)]
struct Title {
    id: Uuid,
    title: String,
    kind: String,
    year: Option<i32>,
    poster_path: Option<String>,
    credits: Option<Value>,
}

impl Title {
    fn present(&self, posters: &Posters) -> Value {
        let poster = posters.url(self.poster_path.as_deref());
        let names = self
            .credits
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|credit| credit.get("name")?.as_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        json!({"id": self.id,"title": self.title,"kind": self.kind,"year": self.year,
            "creator": (!names.is_empty()).then_some(names), "imageUrl": poster,
            "imageId": poster.as_deref().map(picture_id)})
    }
}

async fn films(
    pool: &PgPool,
    user: &str,
    id: Uuid,
    page: Page<'_>,
    direct: bool,
) -> Result<Response, ApiError> {
    let mut rows = sqlx::query_as::<_, Film>(
        r#"
        SELECT f.position, f.name, f.year, f.decision, f.title_id, f.candidates,
               f.watch_count, f.has_review, f.liked, f.watchlist, f.rating
          FROM public.kamille_api_watching_import_films f
          JOIN watching_imports i ON i.id = f.import_id
         WHERE i.user_id = $1 AND f.import_id = $2 AND i.status = 'preview' AND f.position > $3
           AND ($4::text IS NULL
             OR ($4 = 'new' AND (f.decision = 'matched' OR (f.decision = 'review' AND f.title_id IS NOT NULL)))
             OR ($4 = 'needs_choice' AND f.decision IN ('review','not_found') AND f.title_id IS NULL)
             OR ($4 = 'left_out' AND f.decision = 'skipped'))
         ORDER BY f.position LIMIT $5"#,
    )
    .bind(user)
    .bind(id)
    .bind(page.after)
    .bind(page.state)
    .bind(page.limit as i64 + 1)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await
    .map_err(ApiError::mobile)?;
    let ids: Vec<_> = rows
        .iter()
        .flat_map(|row| row.title_id.iter().chain(row.candidates.iter()))
        .copied()
        .collect();
    let mut titles = HashMap::new();
    if !ids.is_empty() {
        // imageOptionsFor schedules a refresh on missing or stale configuration.
        let config: Option<(String, DbJson<Vec<String>>)> = sqlx::query_as(
            "SELECT secure_base_url, poster_sizes FROM tmdb_configuration
             WHERE id = 'images' AND ($2 OR fetched_at >= $1::timestamp - interval '30 days')",
        )
        .bind(chrono::Utc::now().naive_utc())
        .bind(direct)
        .persistent(*PREPARE)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::mobile)?;
        let posters = match config {
            Some((base, sizes)) => Posters::new(base, &sizes),
            None if direct => Posters::load(pool).await?,
            None => return Ok(StatusCode::NO_CONTENT.into_response()),
        };
        let found = sqlx::query_as::<_, Title>(
            "SELECT id, title, kind, year, poster_path, credits
             FROM screen_titles WHERE id = ANY($1)",
        )
        .bind(&ids)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(ApiError::mobile)?;
        for title in found {
            titles.insert(title.id, title.present(&posters));
        }
    }
    let next = (rows.len() > page.limit).then(|| encode(rows[page.limit - 1].position));
    rows.truncate(page.limit);
    let items: Vec<_> = rows.into_iter().map(|row| row.present(&titles)).collect();
    Ok(Json(json!({"items": items,"nextCursor": next})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_requires_a_canonical_decimal_position_in_this_list() {
        for position in [0, 1, 999_999_999] {
            assert_eq!(cursor(&encode(position)), Some(position));
        }
        for invalid in [
            encode(-1),
            encode(1_000_000_000),
            format!("{}=", encode(0)),
            URL_SAFE_NO_PAD.encode(r#"["import-rows","01"]"#),
            URL_SAFE_NO_PAD.encode(r#"["diary","1"]"#),
        ] {
            assert_eq!(cursor(&invalid), None);
        }
    }
}
