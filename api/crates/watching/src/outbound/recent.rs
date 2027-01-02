//! The last films and the shows of now, in the database.
use crate::core::recent::{Film, Show};
use chrono::NaiveDate;
use kamille_platform::{
    database::{Error, record, scalar},
    posters::Posters,
};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

type FilmRow = (
    Uuid,
    Uuid,
    Uuid,
    String,
    Option<i32>,
    Option<Value>,
    Option<String>,
    Option<NaiveDate>,
    bool,
    bool,
    Option<i16>,
);
type ShowRow = (
    Uuid,
    Uuid,
    String,
    Option<String>,
    Option<i32>,
    Option<i64>,
    Option<i64>,
);

/// The last three films in the diary.
pub(crate) async fn films(pool: &PgPool, user: &str) -> Result<Vec<Film>, Error> {
    let films = record::<FilmRow>(
        "SELECT l.id, l.entry_id, t.id AS title_id, t.title, t.year, t.credits, t.poster_path,
                l.watched_on, l.rewatch, e.liked, l.rating
           FROM watch_logs l
           JOIN watch_entries e ON e.id = l.entry_id AND e.user_id = l.user_id
           JOIN screen_titles t ON t.id = e.title_id
          WHERE l.user_id = $1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL AND e.kind = 'movie'
          ORDER BY l.watched_on DESC NULLS LAST, l.logged_at DESC, l.created_at DESC LIMIT 3",
    );
    let films = films.bind(user).fetch_all(pool).await?;
    let film = |(
        id,
        entry_id,
        title_id,
        title,
        year,
        credits,
        poster_path,
        watched_on,
        rewatch,
        liked,
        rating,
    )| Film {
        id,
        entry_id,
        title_id,
        title,
        year,
        credits,
        poster_path,
        watched_on,
        rewatch,
        liked,
        rating,
    };
    Ok(films.into_iter().map(film).collect())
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

/// The three shows that somebody watches now and changed last.
pub(crate) async fn shows(pool: &PgPool, user: &str, today: NaiveDate) -> Result<Vec<Show>, Error> {
    let shows = record::<ShowRow>(SHOWS).bind(user).bind(today);
    let shows = shows.fetch_all(pool).await?;
    let show = |(id, title_id, title, poster_path, season_number, watched, aired)| Show {
        id,
        title_id,
        title,
        poster_path,
        season_number,
        watched,
        aired,
    };
    Ok(shows.into_iter().map(show).collect())
}

/// Whether anything is on the shelf.
pub(crate) async fn has_shelf(pool: &PgPool, user: &str) -> Result<bool, Error> {
    let found = scalar(
        "SELECT EXISTS (SELECT 1 FROM watch_entries WHERE user_id = $1 AND deleted_at IS NULL)",
    );
    Ok(found.bind(user).fetch_one(pool).await?)
}

/// Where the posters are, as TMDB last said.
pub(crate) async fn posters(pool: &PgPool) -> Result<Posters, Error> {
    Ok(Posters::load(pool).await?)
}
