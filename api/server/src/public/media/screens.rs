use crate::{
    database::PREPARE,
    parse_uuid,
    public::{Contract, Repeat},
    screen_search, web_watching,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use kamille_api::jobs::screen_catalogue;
use kamille_platform::{
    catalogue::{Catalogue, Error},
    media_changes::{database, invalid, message, missing, positive, unavailable},
    media_jobs,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) fn error(e: Error) -> Response {
    match e {
        Error::Missing => missing("Title not found"),
        Error::Busy => message(StatusCode::TOO_MANY_REQUESTS, "Too many requests"),
        Error::Waited => Contract::Web.busy(Repeat::Safe),
        _ => unavailable(),
    }
}

#[derive(Default)]
struct Limits {
    calls: HashMap<String, (Instant, u32)>,
}
impl Limits {
    fn hit(&mut self, user: &str, review: bool, now: Instant) -> Option<u64> {
        self.calls
            .retain(|_, (at, _)| now.duration_since(*at) < Duration::from_secs(60));
        let (start, n) = self.calls.entry(user.to_owned()).or_insert((now, 0));
        if *n >= if review { 60 } else { 20 } {
            return Some(60 - now.duration_since(*start).as_secs());
        }
        *n += 1;
        None
    }
}
pub(in crate::public) async fn check(reader: &PgPool, user: &str) -> Result<(), Response> {
    static LIMITS: LazyLock<Mutex<Limits>> = LazyLock::new(Default::default);
    let hit = |review| {
        LIMITS
            .lock()
            .map(|mut l| l.hit(user, review, Instant::now()))
            .map_err(|_| unavailable())
    };
    let Some(mut wait) = hit(false)? else {
        return Ok(());
    };
    if sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM public.watching_imports WHERE user_id=$1 AND status='preview')",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_one(reader)
    .await
    .map_err(database)?
    {
        let Some(delay) = hit(true)? else {
            return Ok(());
        };
        wait = delay;
    }
    Err((
        StatusCode::TOO_MANY_REQUESTS,
        [("retry-after", wait.to_string())],
        Json(json!({"error":"Catalogue unavailable right now. Try again shortly."})),
    )
        .into_response())
}

pub(in crate::public) async fn episodes(
    reader: &PgPool,
    native: &Catalogue,
    user: &str,
    title: Uuid,
    seasons: &[u64],
) -> Result<(), Response> {
    let (tmdb,detail)=sqlx::query_as::<_,(i32,bool)>("SELECT tmdb_id,detail_fetched_at IS NOT NULL FROM public.screen_titles WHERE id=$1 AND kind='tv'")
    .bind(title).persistent(*PREPARE).fetch_optional(reader).await.map_err(database)?.ok_or_else(||missing("Title not found"))?;
    if !detail {
        check(reader, user).await?;
        screen_catalogue::title(native, "tv", tmdb, Some(title))
            .await
            .map_err(error)?;
    }
    let stored=sqlx::query_scalar::<_,i32>("SELECT season_number FROM public.screen_seasons WHERE title_id=$1 AND episodes_fetched_at IS NULL AND season_number=ANY($2) ORDER BY season_number")
       .bind(title).bind(seasons.iter().map(|n|*n as i32).collect::<Vec<_>>()).persistent(*PREPARE).fetch_all(reader).await.map_err(database)?;
    for n in stored {
        check(reader, user).await?;
        screen_catalogue::episodes(native, title, tmdb, n)
            .await
            .map_err(error)?;
    }
    Ok(())
}

pub(in crate::public) async fn results(
    reader: &PgPool,
    native: &Catalogue,
    user: &str,
    q: &str,
    kind: Option<&str>,
    year: Option<i32>,
) -> Result<(&'static str, Vec<Value>), Response> {
    let now = chrono::Utc::now().naive_utc();
    let local = screen_search::cached_screens(reader, q, kind, now, year)
        .await
        .map_err(IntoResponse::into_response)?;
    let remote = async {
        check(reader, user).await?;
        let hits = screen_catalogue::screens(native, q, kind, year)
            .await
            .map_err(error)?;
        // Keep TMDB order. Read the stored version so a search cannot
        // replace full detail or change a diary's stable title identity.
        let sql = format!(
            "SELECT {} FROM jsonb_to_recordset($1) h(kind text,tmdb integer,idx integer)
          JOIN public.screen_titles t ON t.kind=h.kind AND t.tmdb_id=h.tmdb
          WHERE t.blanked_at IS NULL AND t.fetched_at>$2 ORDER BY h.idx",
            web_watching::SUMMARY
        );
        let keys = hits
            .iter()
            .enumerate()
            .map(|(i, h)| json!({"idx":i,"kind":h["kind"],"tmdb":h["tmdb"]}))
            .collect::<Vec<_>>();
        sqlx::query_scalar::<_, Value>(&sql)
            .bind(Value::Array(keys))
            .bind(now - chrono::Duration::days(180))
            .persistent(*PREPARE)
            .fetch_all(reader)
            .await
            .map_err(database)
    }
    .await;
    let (source, rows) = match remote {
        Ok(rows) => ("provider", rows),
        Err(e) if local.is_empty() => return Err(e),
        Err(_) => ("fallback", vec![]),
    };
    let mut seen = HashSet::new();
    let results = rows
        .into_iter()
        .chain(local.into_iter().map(|(row, _)| row))
        .filter(|r| seen.insert(r["id"].clone()))
        .filter(|r| year.is_none_or(|y| r["year"] == y))
        .take(40)
        .collect();
    Ok((source, results))
}

async fn search(
    reader: &PgPool,
    native: &Catalogue,
    user: &str,
    d: &Value,
) -> Result<Response, Response> {
    let q = d["query"].as_str().ok_or_else(invalid)?;
    let kind = d["kind"].as_str();
    let (source, rows) = results(reader, native, user, q, kind, None).await?;
    let images = web_watching::Images::for_catalogue(reader)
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
        if web_watching::Images::load(reader)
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
        return crate::film_credits::cached_filmography(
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
        return crate::film_credits::credits(
            State(reader.clone()),
            Path(raw.into()),
            Query(vec![]),
        )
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
    crate::top_picks::cached_title(reader.clone(), raw.into(), true)
        .await
        .map_err(IntoResponse::into_response)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_budget_is_bounded_and_resets() {
        let mut l = Limits::default();
        let t = Instant::now();
        for _ in 0..20 {
            assert_eq!(l.hit("a", false, t), None);
        }
        assert_eq!(l.hit("a", false, t), Some(60));
        for _ in 0..40 {
            assert_eq!(l.hit("a", true, t), None);
        }
        assert_eq!(l.hit("a", true, t), Some(60));
        assert_eq!(l.hit("b", false, t), None);
        assert_eq!(l.hit("a", false, t + Duration::from_secs(60)), None);
    }
}
