//! Films and shows in the stored catalogue. catalog_search.rs has the books.
use crate::{
    ApiError,
    database::PREPARE,
    js_trim,
    pagination::param,
    title_summary::{Images, SUMMARY},
};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use kamille_shared::search::{normalize, pattern, short};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;

// A local search can use the stored image configuration but must never
// refresh it or contact TMDB. Leave an insufficient cache to the caller.
pub(crate) async fn screens(
    State(pool): State<PgPool>,
    headers: axum::http::HeaderMap,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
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
    let names = |v: &Value| {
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
) -> Result<Vec<(Value, chrono::NaiveDateTime)>, ApiError> {
    let needle = normalize(q);
    if needle.is_empty() {
        return Ok(vec![]);
    }
    let select = format!(
        "SELECT {SUMMARY},t.fetched_at FROM public.screen_titles t
 WHERE t.blanked_at IS NULL AND t.fetched_at > $1 AND ($2::text IS NULL OR t.kind=$2) AND ($3::integer IS NULL OR t.year=$3) AND "
    );
    type Row = (Value, chrono::NaiveDateTime);
    let recent = now - chrono::Duration::days(180);
    let db = |e| ApiError::database(e, "Failed to search titles");
    let names = |v: &Value| {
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
