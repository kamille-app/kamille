//! Local catalogue queries shared by the read API and native provider lookups.
use crate::{
    ApiError, User, book_connection::HardcoverContext, database::PREPARE, nutrition::js_trim,
    pagination::param, reading::public_cover_base,
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use serde_json::json;
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/watching/search", get(screens))
        .route("/api/reading/catalog", get(catalog))
        .route("/api/reading/search", get(search))
        .route("/api/v1/books/search", get(mobile_search))
}
pub(crate) async fn catalog(context: Option<Extension<HardcoverContext>>) -> Response {
    let Some(Extension(ctx)) = context else {
        return StatusCode::NO_CONTENT.into_response();
    };
    Json(json!({"available":ctx.catalog})).into_response()
}
fn space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}
pub(crate) fn normalize(s: &str) -> String {
    s.nfkc()
        .collect::<String>()
        .to_lowercase()
        .split(space)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
fn pattern(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
fn short(s: &str) -> bool {
    static WORD: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"[\p{L}\p{N}]{4}").unwrap());
    !WORD.is_match(s)
}
fn isbn(s: &str) -> bool {
    let v: String = s.chars().filter(|&c| !space(c) && c != '-').collect();
    let digits = |a: &[u8]| a.iter().all(u8::is_ascii_digit);
    let a = v.as_bytes();
    (a.len() == 13 && digits(a))
        || (a.len() == 10
            && digits(&a[..9])
            && (a[9].is_ascii_digit() || matches!(a[9], b'x' | b'X')))
}
#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Hit {
    hardcover_id: i32,
    title: String,
    authors: Vec<String>,
    year: Option<i32>,
    cover_url: Option<String>,
    pages: Option<i32>,
}
/// None without a Hardcover connection.
pub(crate) async fn needs_reconnect(pool: &PgPool, user_id: &str) -> sqlx::Result<Option<bool>> {
    sqlx::query_scalar(
        "SELECT needs_reconnect FROM public.kamille_api_book_connection WHERE user_id=$1",
    )
    .bind(user_id)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
}

/// The app always wants Hardcover's own order, which only the gateway can ask
/// for. This answers an account that may not search at all.
pub(crate) async fn mobile_search(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    context: Option<Extension<HardcoverContext>>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let fallback = || Ok(StatusCode::NO_CONTENT.into_response());
    let q = js_trim(param(&params, "q").unwrap_or(""));
    // Bun words what is wrong with the search, and checks that first.
    if !(1..=200).contains(&q.encode_utf16().count())
        || q.contains('\0')
        || context.is_none_or(|Extension(ctx)| ctx.catalog)
    {
        return fallback();
    }
    let (code, message) = match needs_reconnect(&pool, &user.id)
        .await
        .map_err(ApiError::mobile)?
    {
        Some(false) => return fallback(),
        Some(true) => (
            "hardcover_reconnect",
            "Hardcover has to be connected again, on the website.",
        ),
        None => (
            "hardcover_not_connected",
            "Connect Hardcover to search for books.",
        ),
    };
    Ok((
        StatusCode::CONFLICT,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response())
}

pub(crate) async fn search(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    context: Option<Extension<HardcoverContext>>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let fallback = || Ok(StatusCode::NO_CONTENT.into_response());
    let Some(Extension(ctx)) = context else {
        return fallback();
    };
    let raw = param(&params, "q").unwrap_or("").replace('\0', "");
    let q = js_trim(&raw);
    if !(1..=200).contains(&q.encode_utf16().count()) {
        return fallback();
    }
    if !ctx.catalog {
        let connection = needs_reconnect(&pool, &user.id)
            .await
            .map_err(|e| ApiError::database(e, "Failed to check book access"))?;
        if connection != Some(false) {
            let message = if connection == Some(true) {
                "Reconnect Hardcover"
            } else {
                "Connect Hardcover to search for books."
            };
            return Ok((StatusCode::CONFLICT, Json(json!({"error":message}))).into_response());
        }
    }
    let needle = normalize(q);
    if needle.encode_utf16().count() < 3 || isbn(q) || param(&params, "source") == Some("provider")
    {
        return fallback();
    }
    let hits = cached_books(&pool, needle.clone(), true, None).await?;
    let names: HashSet<_> = hits
        .iter()
        .map(|h| normalize(&h.title))
        .filter(|t| t.starts_with(&needle))
        .collect();
    if names.len() < 3 {
        return fallback();
    }
    Ok(Json(json!({"source":"local","results":hits})).into_response())
}

async fn cached_books(
    pool: &PgPool,
    needle: String,
    prefix_only: bool,
    editions: Option<Vec<uuid::Uuid>>,
) -> Result<Vec<Hit>, ApiError> {
    // Filter and rank on indexed columns. Join the restricted view for
    // presentation only, after the catalogue query has selected ten IDs.
    let mut sql = QueryBuilder::<Postgres>::new("WITH cdn AS (SELECT ");
    sql.push_bind(public_cover_base()).push("::text AS base) SELECT b.hardcover_book_id AS hardcover_id,b.title,b.authors,b.first_publication_year AS year,b.page_count AS pages,
 CASE WHEN b.public_cover_key IS NOT NULL AND (SELECT base FROM cdn) IS NOT NULL THEN (SELECT base FROM cdn) || '/' || b.public_cover_key
 WHEN b.public_cover_key IS NOT NULL THEN '/api/files/' || b.cover_file_id::text || '/view'
 WHEN starts_with(b.cover_source_url,'https://') THEN b.cover_source_url END AS cover_url
 FROM (SELECT id, title, hardcover_book_id FROM public.books WHERE ");
    let prefix = format!("{}%", pattern(&needle));
    if let Some(ids) = editions {
        sql.push("id=ANY(").push_bind(ids).push(") ORDER BY title,hardcover_book_id LIMIT 10) h JOIN public.kamille_api_books b ON b.id=h.id ORDER BY h.title,h.hardcover_book_id");
    } else if prefix_only && short(&needle) {
        sql.push("lower(title) COLLATE \"C\" LIKE ").push_bind(prefix).push(" ORDER BY lower(title) COLLATE \"C\",hardcover_book_id LIMIT 10) h JOIN public.kamille_api_books b ON b.id=h.id ORDER BY lower(h.title) COLLATE \"C\",h.hardcover_book_id");
    } else {
        for (i, word) in needle.split(' ').take(6).enumerate() {
            if i > 0 {
                sql.push(" AND ");
            }
            sql.push("public.book_search_text(title,authors) ILIKE ")
                .push_bind(format!("%{}%", pattern(word)));
        }
        sql.push(" ORDER BY (lower(title)=").push_bind(&needle).push(") DESC,(title ILIKE ").push_bind(&prefix).push(") DESC,title,hardcover_book_id LIMIT 10) h JOIN public.kamille_api_books b ON b.id=h.id ORDER BY (lower(h.title)=").push_bind(&needle).push(") DESC,(h.title ILIKE ").push_bind(&prefix).push(") DESC,h.title,h.hardcover_book_id");
    }
    sql.build_query_as::<Hit>()
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::database(e, "Failed to search books"))
}

#[cfg(feature = "native-auth")]
pub(crate) async fn provider_books(
    reader: &PgPool,
    catalogue: &kamille_api::jobs::catalogue::Catalogue,
    user: &str,
    q: &str,
    local_first: bool,
) -> Result<Response, ApiError> {
    use kamille_api::jobs::catalogue::Error;
    let needle = normalize(q);
    let shared = needs_reconnect(reader, user)
        .await
        .map_err(|e| ApiError::database(e, "Failed to check book access"))?
        != Some(false);
    let editions = if isbn(q) {
        let compact = q
            .chars()
            .filter(|&c| !space(c) && c != '-')
            .collect::<String>()
            .to_ascii_uppercase();
        Some(catalogue.editions(&compact).await.unwrap_or_default())
    } else {
        None
    };
    let mut cached = if needle.is_empty() {
        vec![]
    } else {
        cached_books(reader, needle.clone(), true, editions.clone())
            .await
            .unwrap_or_default()
    };
    if local_first && editions.is_some() && !cached.is_empty() {
        return Ok(Json(json!({"source":"local","results":cached})).into_response());
    }
    match catalogue.search_books(user, q, &needle, shared).await {
        Ok(mut hits) => {
            let seen: HashSet<_> = hits
                .iter()
                .filter_map(|h| h["hardcoverId"].as_i64())
                .collect();
            hits.extend(
                cached
                    .into_iter()
                    .filter(|b| !seen.contains(&i64::from(b.hardcover_id)))
                    .map(|b| json!(b)),
            );
            Ok(Json(json!({"source":"provider","results":hits})).into_response())
        }
        Err(Error::Busy) => Err(ApiError::Web(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many book searches. Try again in a minute.",
        )),
        Err(_) => {
            if editions.is_none()
                && !needle.is_empty()
                && short(&needle)
                && let Ok(full) = cached_books(reader, needle, false, None).await
                && !full.is_empty()
            {
                cached = full;
            }
            if cached.is_empty() {
                return Err(ApiError::Web(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Catalogue unavailable right now. Try again shortly.",
                ));
            }
            Ok(Json(json!({"source":"fallback","results":cached})).into_response())
        }
    }
}

// A local search can use the stored image configuration but must never
// refresh it or contact TMDB. Let the gateway handle an insufficient cache.
pub(crate) async fn screens(
    State(pool): State<PgPool>,
    headers: axum::http::HeaderMap,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    use crate::web_watching::Images;
    let fallback = || Ok(StatusCode::NO_CONTENT.into_response());
    if !headers.get("x-kamille-tmdb").is_some_and(|v| v == "1")
        || param(&params, "source") == Some("provider")
    {
        return fallback();
    }
    let raw = param(&params, "q").unwrap_or("").replace('\0', "");
    let q = js_trim(&raw);
    let needle = normalize(q);
    let kind = param(&params, "kind").filter(|v| !v.is_empty());
    if !matches!(kind, None | Some("movie" | "tv"))
        || q.encode_utf16().count() > 200
        || needle.encode_utf16().count() < 3
    {
        return fallback();
    }
    let Some(images) = Images::load(&pool).await? else {
        return fallback();
    };
    let now = chrono::Utc::now().naive_utc();
    let mut hits = cached_screens(&pool, q, kind, now, None).await?;
    let names = |v: &serde_json::Value| {
        ["title", "originalTitle"].map(|k| normalize(v[k].as_str().unwrap_or_default()))
    };
    let fresh = now - chrono::Duration::days(150);
    let distinct: HashSet<_> = hits
        .iter()
        .filter(|(_, at)| *at > fresh)
        .filter_map(|(v, _)| names(v).into_iter().find(|n| n.starts_with(&needle)))
        .collect();
    if distinct.len() < 3 {
        return fallback();
    }
    let results: Vec<_> = hits.drain(..).map(|(row, _)| images.present(row)).collect();
    Ok(Json(json!({"source":"local","results":results})).into_response())
}

pub(crate) async fn cached_screens(
    pool: &PgPool,
    q: &str,
    kind: Option<&str>,
    now: chrono::NaiveDateTime,
    year: Option<i32>,
) -> Result<Vec<(serde_json::Value, chrono::NaiveDateTime)>, ApiError> {
    use crate::web_watching::SUMMARY;
    let needle = normalize(q);
    if needle.is_empty() {
        return Ok(vec![]);
    }
    let select = format!(
        "SELECT {SUMMARY},t.fetched_at FROM public.screen_titles t
 WHERE t.blanked_at IS NULL AND t.fetched_at > $1 AND ($2::text IS NULL OR t.kind=$2) AND ($3::integer IS NULL OR t.year=$3) AND "
    );
    type Row = (serde_json::Value, chrono::NaiveDateTime);
    let recent = now - chrono::Duration::days(180);
    let db = |e| ApiError::database(e, "Failed to search titles");
    let names = |v: &serde_json::Value| {
        ["title", "originalTitle"].map(|k| normalize(v[k].as_str().unwrap_or_default()))
    };
    let hits: Vec<Row> = if short(&needle) {
        let sql = format!(
            r#"({select}lower(t.title) COLLATE "C" LIKE $4
 ORDER BY lower(t.title) COLLATE "C", t.tmdb_id LIMIT 20)
 UNION ALL
 ({select}t.original_title IS NOT NULL AND lower(t.original_title) COLLATE "C" LIKE $4
 ORDER BY lower(t.original_title) COLLATE "C", t.tmdb_id LIMIT 20)"#
        );
        let mut rows: Vec<Row> = sqlx::query_as(&sql)
            .bind(recent)
            .bind(kind)
            .bind(year)
            .bind(format!("{}%", pattern(&needle)))
            .persistent(*PREPARE)
            .fetch_all(pool)
            .await
            .map_err(db)?;
        let mut seen = HashSet::new();
        rows.retain(|(v, _)| seen.insert(v["id"].clone()));
        rows.sort_by_key(|(v, _)| !names(v).contains(&needle));
        rows.truncate(20);
        rows
    } else {
        let sql=format!("{select}(t.title ILIKE $4 OR t.original_title ILIKE $4)
 ORDER BY (lower(t.title)=lower($5) OR lower(coalesce(t.original_title,''))=lower($5)) DESC NULLS LAST,
 (t.title ILIKE $6 OR coalesce(t.original_title,'') ILIKE $6) DESC NULLS LAST,
 t.detail_fetched_at DESC NULLS LAST,t.title LIMIT 20");
        let escaped = pattern(q);
        sqlx::query_as(&sql)
            .bind(recent)
            .bind(kind)
            .bind(year)
            .bind(format!("%{escaped}%"))
            .bind(q)
            .bind(format!("{escaped}%"))
            .persistent(*PREPARE)
            .fetch_all(pool)
            .await
            .map_err(db)?
    };
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_compatibility_characters_and_escapes_patterns() {
        assert_eq!(normalize("  ＡＢＣ\u{feff}  Hill "), "abc hill");
        assert_eq!(pattern(r"100%_\a"), r"100\%\_\\a");
        assert!(short("a bc"));
        assert!(!short("漢字東京"));
        assert!(isbn("0-12345678-X"));
        assert!(isbn("9781234567897"));
        assert!(!isbn("not an isbn"));
    }
}
