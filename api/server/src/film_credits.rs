//! Authenticated reads of the shared movie catalogue. Bun owns sync, provider
//! reservations and joining ongoing refreshes. No diary or shelf joins here.
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Duration, NaiveDateTime, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError,
    database::PREPARE,
    pagination::param,
    parse_uuid,
    title_summary::{Images, SUMMARY},
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/watching/movies/{id}/credits", get(credits))
        .route(
            "/api/watching/movies/{id}/credits/{personId}",
            get(filmography),
        )
}

fn movie_id(raw: &str) -> Result<Uuid, ApiError> {
    parse_uuid(raw).ok_or_else(|| ApiError::not_found("Movie not found"))
}

#[derive(FromRow)]
struct Credit {
    fetched_at: NaiveDateTime,
    movie_credits_at: Option<NaiveDateTime>,
    member: Option<Value>,
}

pub(crate) async fn credits(
    State(pool): State<PgPool>,
    Path(raw): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let id = movie_id(&raw)?;
    let now = Utc::now().naive_utc();
    let cutoff = now - Duration::days(180);
    // Preserve the movie and its sync marker even when no credits survive.
    let rows = sqlx::query_as::<_, Credit>(
        "SELECT t.fetched_at, t.movie_credits_at,
            CASE WHEN p.tmdb_id IS NOT NULL THEN jsonb_build_object(
                'id', p.tmdb_id, 'name', p.name, 'role', c.role, 'character', c.character
            ) END AS member
         FROM screen_titles t
         LEFT JOIN screen_movie_credits c ON c.title_id = t.id
            AND c.source = 'movie' AND c.fetched_at > $2
         LEFT JOIN screen_people p ON p.tmdb_id = c.person_id AND p.fetched_at > $2
         WHERE t.id = $1 AND t.kind = 'movie' AND t.blanked_at IS NULL
         ORDER BY c.position, p.tmdb_id",
    )
    .bind(id)
    .bind(cutoff)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load movie credits"))?;
    let movie = rows
        .first()
        .ok_or_else(|| ApiError::not_found("Movie not found"))?;
    if param(&params, "sync") == Some("1")
        && movie
            .movie_credits_at
            .is_none_or(|at| at < now - Duration::days(30))
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if movie.fetched_at <= cutoff {
        return Err(ApiError::not_found("Movie credits unavailable"));
    }
    let complete = movie.movie_credits_at.is_some_and(|at| at > cutoff);
    let (directors, actors): (Vec<_>, Vec<_>) = rows
        .into_iter()
        .filter_map(|row| row.member)
        .partition(|member| member["role"] == "director");
    Ok(Json(json!({"complete":complete, "directors":directors, "actors":actors})).into_response())
}

fn person_id(raw: &str) -> Result<i32, &'static str> {
    if raw.is_empty()
        || raw.len() > 10
        || raw.starts_with('0')
        || !raw.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("must be matched by ^[1-9][0-9]{0,9}$");
    }
    raw.parse().map_err(|_| "must be at most 2147483647")
}

fn database(error: sqlx::Error) -> ApiError {
    ApiError::database(error, "Failed to load filmography")
}

#[derive(FromRow)]
struct Film {
    summary: Value,
    acting: bool,
    directing: bool,
    part: Option<String>,
    ambiguous: bool,
}

async fn filmography(
    State(pool): State<PgPool>,
    Path((raw, person)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    cached_filmography(pool, raw, person, false).await
}
pub(crate) async fn cached_filmography(
    pool: PgPool,
    raw: String,
    person: String,
    allow_stale: bool,
) -> Result<Response, ApiError> {
    let id = movie_id(&raw)?;
    let person = match person_id(&person) {
        Ok(value) => value,
        Err(message) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({"error":"Invalid request payload",
                "details":{"fieldErrors":{}, "formErrors":[message]}})),
            )
                .into_response());
        }
    };
    let now = Utc::now().naive_utc();
    let cutoff = now - Duration::days(180);
    // A person-sourced link alone never authorizes the lookup.
    let (name, at): (String, Option<NaiveDateTime>) = sqlx::query_as(
        "SELECT p.name, p.filmography_at
         FROM screen_movie_credits c
         JOIN screen_titles t ON t.id = c.title_id
         JOIN screen_people p ON p.tmdb_id = c.person_id
         WHERE c.title_id = $1 AND c.person_id = $2 AND c.source = 'movie'
           AND t.kind = 'movie' AND t.blanked_at IS NULL
           AND t.fetched_at > $3 AND c.fetched_at > $3 AND p.fetched_at > $3
         LIMIT 1",
    )
    .bind(id)
    .bind(person)
    .bind(cutoff)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(database)?
    .ok_or_else(|| ApiError::not_found("Movie credit not found"))?;
    let complete = at.is_some_and(|at| at >= now - Duration::days(30));
    if !complete && !allow_stale {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    // Both sources contribute roles. Only the most recent non-null acting
    // character survives, and the catalogue summary omits the long overview.
    let movies = sqlx::query_as::<_, Film>(&format!(
        "WITH parts AS (
            SELECT title_id, bool_or(role = 'actor') AS acting,
                bool_or(role = 'director') AS directing,
                (array_agg(c.character ORDER BY fetched_at DESC,source,character)
                    FILTER (WHERE role = 'actor' AND c.character IS NOT NULL))[1] AS part,
                count(DISTINCT c.character) FILTER (WHERE role = 'actor') > 1 AND
                count(DISTINCT fetched_at) FILTER (WHERE role = 'actor') = 1 AS ambiguous
            FROM screen_movie_credits c
            WHERE person_id = $2 AND title_id <> $1 AND fetched_at > $3
            GROUP BY title_id
         ), t AS (
            SELECT id, kind, tmdb_id, imdb_id, title, original_title, year, release_date,
                NULL::text AS overview, poster_path, backdrop_path, credits, runtime_minutes,
                genres, detail_fetched_at, blanked_at
            FROM screen_titles
            WHERE kind = 'movie' AND blanked_at IS NULL AND fetched_at > $3
         )
         SELECT {SUMMARY} AS summary, acting, directing, part, ambiguous
         FROM parts JOIN t ON t.id = parts.title_id
         ORDER BY t.year DESC NULLS LAST, t.title, t.tmdb_id"
    ))
    .bind(id)
    .bind(person)
    .bind(cutoff)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(database)?;

    // At most one actor row per source. If their timestamps tie and the
    // character names disagree, only the original query can pick the winner.
    if !allow_stale && movies.iter().any(|film| film.ambiguous) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    // imageOptionsFor(deps, false) never schedules work. Keep older image
    // sizes up to the hard expiry, then use the default base and preferences.
    let images: Images = sqlx::query_as(
        "SELECT coalesce(i.secure_base_url, 'https://image.tmdb.org/t/p/') AS secure_base_url,
            coalesce(i.poster_sizes, '[]') AS poster_sizes,
            coalesce(i.backdrop_sizes, '[]') AS backdrop_sizes
         FROM (VALUES ('images')) AS config(id)
         LEFT JOIN tmdb_configuration i ON i.id = config.id AND i.fetched_at > $1",
    )
    .bind(cutoff)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(database)?;
    let movies: Vec<_> = movies
        .into_iter()
        .map(|film| {
            json!({
                "title": images.present(film.summary),
                "acting": film.acting,
                "directing": film.directing,
                "character": film.part,
            })
        })
        .collect();
    Ok(Json(json!({"name":name, "complete":complete, "movies":movies})).into_response())
}

#[cfg(test)]
mod tests {
    use super::person_id;

    #[test]
    fn validates_decimal_person_ids_before_the_database_lookup() {
        assert_eq!(person_id("1"), Ok(1));
        assert_eq!(person_id("2147483647"), Ok(i32::MAX));
        assert_eq!(person_id("2147483648"), Err("must be at most 2147483647"));
        for id in ["0", "01", "-1", "+1", "1e2", " 42", "10000000000"] {
            assert_eq!(person_id(id), Err("must be matched by ^[1-9][0-9]{0,9}$"));
        }
    }
}
