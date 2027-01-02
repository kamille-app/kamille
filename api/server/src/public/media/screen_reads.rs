//! The reads of the website for which the stored catalogue was not enough.
use super::screens::{check, error, results};
use crate::{database::PREPARE, film_credits, parse_uuid, title_page, title_summary::Images};
use axum::{
    Json,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use kamille_api::jobs::screen_catalogue;
use kamille_platform::{
    catalogue::Catalogue,
    media_changes::{database, invalid, missing, positive},
    media_jobs,
};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn search(
    reader: &PgPool,
    native: &Catalogue,
    user: &str,
    d: &Value,
) -> Result<Response, Response> {
    let q = d["query"].as_str().ok_or_else(invalid)?;
    let kind = d["kind"].as_str();
    let (source, rows) = results(reader, native, user, q, kind, None).await?;
    let images = Images::for_catalogue(reader)
        .await
        .map_err(IntoResponse::into_response)?;
    let results = rows
        .into_iter()
        .map(|r| images.present(r))
        .collect::<Vec<_>>();
    Ok(Json(json!({"results":results,"source":source})).into_response())
}

pub(super) async fn read(
    reader: &PgPool,
    writer: &PgPool,
    native: &Catalogue,
    user: &str,
    action: &str,
    d: &Value,
) -> Result<Response, Response> {
    if action == "search-screens" || action == "catalog-title" {
        if Images::load(reader)
            .await
            .map_err(IntoResponse::into_response)?
            .is_none()
        {
            media_jobs::queue(writer, user, "refresh-images", json!({})).await?;
        }
        if action == "search-screens" {
            return search(reader, native, user, d).await;
        }
    }
    let raw = d["id"].as_str().ok_or_else(invalid)?;
    let id = parse_uuid(raw).ok_or_else(invalid)?;
    if action == "movie-person" {
        let person = positive(&d["person"]).ok_or_else(invalid)?;
        // A failed or already leased refresh still serves the verified
        // cached credits with complete=false.
        if check(reader, user).await.is_ok() {
            let _ = screen_catalogue::person(native, id, person).await;
        }
        return film_credits::cached_filmography(
            reader.clone(),
            raw.into(),
            person.to_string(),
            true,
        )
        .await
        .map_err(IntoResponse::into_response);
    }
    let (kind, key, known) = sqlx::query_as::<_, (String, i32, bool)>(
        "SELECT kind,tmdb_id,detail_fetched_at IS NOT NULL FROM public.screen_titles WHERE id=$1",
    )
    .bind(id)
    .persistent(*PREPARE)
    .fetch_optional(reader)
    .await
    .map_err(database)?
    .ok_or_else(|| missing("Title not found"))?;
    if action == "movie-credits" {
        if check(reader, user).await.is_ok() {
            let _ = screen_catalogue::title(native, "movie", key, Some(id)).await;
        }
        return film_credits::credits(State(reader.clone()), Path(raw.into()), Query(vec![]))
            .await
            .map_err(IntoResponse::into_response);
    }
    if !known {
        check(reader, user).await?;
        screen_catalogue::title(native, &kind, key, Some(id))
            .await
            .map_err(error)?;
    } else {
        // Cache first on refresh. The selected title may have no follower.
        let native = native.clone();
        if check(reader, user).await.is_ok() {
            tokio::spawn(async move {
                let _ = screen_catalogue::title(&native, &kind, key, Some(id)).await;
            });
        }
    }
    title_page::cached_title(reader.clone(), raw.into(), true)
        .await
        .map_err(IntoResponse::into_response)
}
