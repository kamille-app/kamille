//! Recent media is a read of the caller's shelves and the cached catalog.
//! Direct web callers supply their own Spotify projection. The private route
//! still hands Spotify and signed mobile covers back to its caller.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User, book_details::picture_id, database::PREPARE, media_reads::Posters,
    reading::public_cover_base,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/dashboard/media", get(dashboard))
        .route("/api/v1/home/media", get(home))
}

pub(crate) async fn dashboard(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    dashboard_with_music(&pool, &user.id, None).await
}

pub(crate) async fn dashboard_with_music(
    pool: &PgPool,
    user: &str,
    music: Option<Value>,
) -> Result<Response, ApiError> {
    let (spotify, hardcover, synced_at): (bool, bool, Option<String>) = sqlx::query_as(
        r#"SELECT count(*) FILTER (WHERE provider_slug = 'spotify') > 0,
                  count(*) FILTER (WHERE provider_slug = 'hardcover') > 0,
                  to_char(max(last_synced_at), 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
             FROM public.kamille_api_dashboard_media WHERE user_id = $1"#,
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
    .map_err(|err| ApiError::database(err, "Could not load recent media."))?;
    if spotify && music.is_none() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let mut media = shelves(pool, user, hardcover, false, false).await;
    media["syncedAt"] = json!(synced_at);
    media["hardcover"] = json!(hardcover);
    media["music"] = if spotify {
        music.unwrap_or_default()
    } else {
        Value::Null
    };
    Ok(crate::web_json(media))
}

pub(crate) async fn home(
    #[cfg(feature = "native-auth")] direct: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let hardcover = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM public.kamille_api_mobile_hardcover WHERE user_id = $1)",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    #[cfg(feature = "native-auth")]
    let private = direct.is_none();
    #[cfg(not(feature = "native-auth"))]
    let private = true;
    let media = shelves(&pool, &user.id, hardcover, true, private).await;
    #[cfg(feature = "native-auth")]
    let media = if let Some(Extension(writer)) = direct {
        let mut media = media;
        for shelf in ["reading", "finished"] {
            if let Some(items) = media
                .get_mut("books")
                .and_then(|books| books.get_mut(shelf))
                .and_then(Value::as_array_mut)
            {
                for item in items {
                    crate::public::book_cover(&writer, &user.id, item).await;
                }
            }
        }
        media
    } else {
        media
    };
    if media.is_null() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(media).into_response())
}

// As in readShelves, a failure on one shelf leaves the other visible.
fn settle<T: Default>(result: Result<T, sqlx::Error>) -> T {
    result.unwrap_or_else(|error| {
        ApiError::log_database_error(error);
        T::default()
    })
}

async fn shelves(
    pool: &PgPool,
    owner: &str,
    hardcover: bool,
    mobile: bool,
    defer_covers: bool,
) -> Value {
    let books = settle(books(pool, owner, hardcover).await);
    if defer_covers && books.iter().flatten().any(|b| b.needs_signing) {
        return Value::Null;
    }
    let books = books.map(|rows| {
        let mut reading = Vec::new();
        let mut finished = Vec::new();
        for row in rows {
            if row.reading {
                reading.push(row.present(mobile));
            } else {
                finished.push(row.present(mobile));
            }
        }
        json!({ "reading": reading, "finished": finished })
    });
    let watching = settle(watching(pool, owner, mobile).await);
    json!({ "books": books, "watching": watching })
}

#[derive(FromRow)]
struct Book {
    id: Uuid,
    hardcover_book_id: i32,
    title: String,
    authors: Vec<String>,
    cover_url: Option<String>,
    needs_signing: bool,
    reading: bool,
    page_count: Option<i32>,
    progress_pages: Option<i32>,
    progress_percent: Option<f64>,
    finished_on: Option<NaiveDate>,
    finish_precision: Option<i16>,
    rating: Option<f64>,
}

fn names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

impl Book {
    fn present(&self, mobile: bool) -> Value {
        let authors = names(self.authors.iter().map(String::as_str));
        let mut book = json!({
            "id": self.id, "title": self.title, "authors": authors, "coverUrl": self.cover_url
        });
        if mobile {
            book["id"] = json!(self.hardcover_book_id.to_string());
            book["coverId"] = json!(self.cover_url.as_deref().map(picture_id));
            if authors.is_empty() {
                book["authors"] = Value::Null;
            }
        }
        if self.reading {
            book["pageCount"] = json!(self.page_count);
            if mobile {
                let percent = match self.page_count {
                    Some(n) if n > 0 => self
                        .progress_pages
                        .map(|p| f64::from(p) / f64::from(n) * 100.0),
                    _ => self.progress_percent,
                };
                book["currentPage"] = json!(self.progress_pages);
                book["progressPercent"] =
                    json!(percent.map(|p| p.round().clamp(0.0, 100.0) as i32));
            } else {
                book["progressPages"] = json!(self.progress_pages);
                book["progressPercent"] = json!(self.progress_percent);
            }
        } else {
            book["finishedOn"] = json!(self.finished_on);
            book["rating"] = json!(self.rating);
            if mobile {
                book["finishedOnPrecision"] = json!(match self.finish_precision {
                    Some(2) => "month",
                    Some(3) => "year",
                    _ => "day",
                });
            } else {
                book["finishPrecision"] = json!(self.finish_precision);
            }
        }
        book
    }
}

async fn books(
    pool: &PgPool,
    owner: &str,
    hardcover: bool,
) -> Result<Option<Vec<Book>>, sqlx::Error> {
    if !hardcover {
        let has_shelf: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM reading_entries WHERE user_id = $1 AND deleted_at IS NULL)",
        )
        .bind(owner)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await?;
        if !has_shelf {
            return Ok(None);
        }
    }

    // Take the finish date and its precision from the same session, even
    // when there are multiple finishes on the same day.
    sqlx::query_as(
        r#"WITH shown AS (
            (SELECT e.id, e.book_id, e.updated_at, e.rating, true AS reading,
                    s.progress_pages, s.progress_percent, s.finished_on, s.finish_precision
               FROM reading_entries e
               LEFT JOIN reading_sessions s ON s.entry_id = e.id AND s.user_id = e.user_id
                    AND s.deleted_at IS NULL AND s.finished_on IS NULL
              WHERE e.user_id = $1 AND e.deleted_at IS NULL AND e.status = 'currently_reading'
              ORDER BY e.updated_at DESC LIMIT 2)
            UNION ALL
            (SELECT e.id, e.book_id, e.updated_at, e.rating, false, NULL, NULL,
                    s.finished_on, s.finish_precision
               FROM reading_entries e
               LEFT JOIN LATERAL (
                   SELECT finished_on, finish_precision FROM reading_sessions
                    WHERE entry_id = e.id AND user_id = e.user_id
                      AND deleted_at IS NULL AND finished_on IS NOT NULL
                    ORDER BY finished_on DESC, id DESC LIMIT 1
               ) s ON true
              WHERE e.user_id = $1 AND e.deleted_at IS NULL AND e.status = 'read'
              ORDER BY s.finished_on DESC NULLS LAST, e.updated_at DESC LIMIT 3)
        )
        SELECT e.id, b.hardcover_book_id, b.title, b.authors, e.reading, b.page_count,
               e.progress_pages, e.progress_percent::float8, e.finished_on,
               e.finish_precision, e.rating::float8,
               b.cover_ready AND (b.public_cover_key IS NULL OR $2::text IS NULL) AS needs_signing,
               CASE WHEN b.public_cover_key IS NOT NULL AND $2::text IS NOT NULL
                      THEN $2 || '/' || b.public_cover_key
                    WHEN b.cover_ready THEN '/api/files/' || b.cover_file_id::text || '/view'
                    WHEN starts_with(b.cover_source_url, 'https://') THEN b.cover_source_url
               END AS cover_url
          FROM shown e JOIN public.kamille_api_books b ON b.id = e.book_id
         ORDER BY e.finished_on DESC NULLS LAST, e.updated_at DESC"#,
    )
    .bind(owner)
    .bind(public_cover_base())
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await
    .map(Some)
}

#[derive(FromRow)]
struct Film {
    id: Uuid,
    entry_id: Uuid,
    title_id: Uuid,
    title: String,
    year: Option<i32>,
    credits: Option<Value>,
    poster_path: Option<String>,
    watched_on: Option<NaiveDate>,
    rewatch: bool,
    liked: bool,
    rating: Option<i16>,
}

impl Film {
    fn present(&self, posters: &Posters, mobile: bool) -> Value {
        let director = names(
            self.credits
                .as_ref()
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|credit| credit.get("name")?.as_str()),
        );
        let poster = posters.url(self.poster_path.as_deref());
        let mut film = json!({
            "id": self.id, "title": self.title, "year": self.year,
            "director": (!director.is_empty()).then_some(director),
            "posterUrl": poster, "watchedOn": self.watched_on,
            "rating": self.rating.map(|rating| f64::from(rating) / 2.0),
        });
        if mobile {
            film["titleId"] = json!(self.title_id);
            film["posterId"] = json!(poster.as_deref().map(picture_id));
            film["isFavorite"] = json!(self.liked);
            film["isRewatch"] = json!(self.rewatch);
        } else {
            film["entryId"] = json!(self.entry_id);
            film["liked"] = json!(self.liked);
            film["rewatch"] = json!(self.rewatch);
        }
        film
    }
}

#[derive(FromRow)]
struct Show {
    id: Uuid,
    title_id: Uuid,
    title: String,
    poster_path: Option<String>,
    season_number: Option<i32>,
    watched: Option<i64>,
    aired: Option<i64>,
}

impl Show {
    fn present(&self, posters: &Posters, mobile: bool) -> Value {
        let poster = posters.url(self.poster_path.as_deref());
        let (caption, percent) = match (self.season_number, self.watched, self.aired) {
            (Some(season), Some(watched), Some(aired)) if aired > 0 => (
                Some(format!("Season {season} · Ep {watched} of {aired}")),
                (watched as f64 / aired as f64 * 100.0).round() as i32,
            ),
            _ => (None, 0),
        };
        if mobile {
            json!({"titleId": self.title_id, "title": self.title, "posterUrl": poster,
                   "posterId": poster.as_deref().map(picture_id), "caption": caption,
                   "progressPercent": percent})
        } else {
            json!({"id": self.id, "title": self.title, "posterUrl": poster,
                   "caption": caption, "percent": percent})
        }
    }
}

// A missing date counts only after a later regular episode airs or the show ends.
// Focus on the first season with an unwatched aired episode, or the last aired
// season if caught up. Until every season is loaded the caption stays empty.
const SHOWS: &str = r#"
WITH shows AS (
    SELECT e.id, e.title_id, e.updated_at, t.title, t.poster_path, t.tv_status, t.detail_fetched_at
      FROM watch_entries e JOIN screen_titles t ON t.id = e.title_id
     WHERE e.user_id = $1 AND e.deleted_at IS NULL AND e.kind = 'tv' AND e.status = 'watching'
     ORDER BY e.updated_at DESC, e.id DESC LIMIT 3
)
SELECT s.id, s.title_id, s.title, s.poster_path, focus.season_number, focus.watched, focus.aired
  FROM shows s
  LEFT JOIN LATERAL (
      SELECT season_number, count(*) FILTER (WHERE played) AS watched, count(*) AS aired
        FROM (
            SELECT ep.season_number, p.episode_id IS NOT NULL AS played,
                   coalesce(ep.air_date <= $2,
                       s.tv_status IN ('Ended', 'Canceled') OR
                       bool_or(ep.air_date <= $2) OVER (
                           ORDER BY ep.season_number DESC, ep.episode_number DESC
                       )) AS aired
              FROM screen_episodes ep
              LEFT JOIN watch_episode_plays p ON p.entry_id = s.id AND p.episode_id = ep.id
                   AND p.user_id = $1 AND p.deleted_at IS NULL
             WHERE ep.title_id = s.title_id AND ep.season_number <> 0
               AND s.detail_fetched_at IS NOT NULL
               AND (SELECT bool_and(episodes_fetched_at IS NOT NULL)
                      FROM screen_seasons WHERE title_id = s.title_id)
        ) episodes
       WHERE aired
       GROUP BY season_number
       ORDER BY CASE WHEN NOT bool_and(played) THEN season_number END NULLS LAST,
                season_number DESC
       LIMIT 1
  ) focus ON true
 ORDER BY s.updated_at DESC, s.id DESC"#;

async fn watching(pool: &PgPool, owner: &str, mobile: bool) -> Result<Value, sqlx::Error> {
    let films = sqlx::query_as::<_, Film>(
        "SELECT l.id, l.entry_id, t.id AS title_id, t.title, t.year, t.credits, t.poster_path,
                l.watched_on, l.rewatch, e.liked, l.rating
           FROM watch_logs l
           JOIN watch_entries e ON e.id = l.entry_id AND e.user_id = l.user_id
           JOIN screen_titles t ON t.id = e.title_id
          WHERE l.user_id = $1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL AND e.kind = 'movie'
          ORDER BY l.watched_on DESC NULLS LAST, l.logged_at DESC, l.created_at DESC LIMIT 3",
    )
    .bind(owner)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?;
    let shows = sqlx::query_as::<_, Show>(SHOWS)
        .bind(owner)
        .bind(chrono::Utc::now().date_naive())
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await?;
    if films.is_empty() && shows.is_empty() {
        let has_shelf: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM watch_entries WHERE user_id = $1 AND deleted_at IS NULL)",
        )
        .bind(owner)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await?;
        return Ok(if has_shelf {
            json!({"films": [], "shows": []})
        } else {
            Value::Null
        });
    }

    let config: Option<(String, sqlx::types::Json<Vec<String>>)> = sqlx::query_as(
        "SELECT secure_base_url, poster_sizes FROM tmdb_configuration WHERE id = 'images'",
    )
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await?;
    let posters = match config {
        Some((base, sizes)) => Posters::new(base, &sizes),
        None => Posters::new("https://image.tmdb.org/t/p/".into(), &[]),
    };
    let films: Vec<_> = films
        .iter()
        .map(|film| film.present(&posters, mobile))
        .collect();
    let shows: Vec<_> = shows
        .iter()
        .map(|show| show.present(&posters, mobile))
        .collect();
    Ok(json!({"films": films, "shows": shows}))
}
