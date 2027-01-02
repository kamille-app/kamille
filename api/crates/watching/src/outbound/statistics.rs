//! The shelf and the diary in numbers, in the database.
use crate::core::statistics::{Totals, Watch, Watches};
use chrono::NaiveDate;
use kamille_platform::database::{Error, record, scalar};
use kamille_shared::stats_period::Range;
use serde_json::Value;
use sqlx::{PgPool, types::Json};
use std::collections::BTreeMap;

type Year = (
    i64,
    i64,
    i64,
    Json<BTreeMap<i16, i64>>,
    Json<BTreeMap<String, i64>>,
);
type Period = (NaiveDate, i64, i64, i64, i64, f64, i64);

/// What was watched in a year, and the shelf as it is now.
pub(crate) async fn year_totals(pool: &PgPool, user: &str, year: i32) -> Result<Totals, Error> {
    // A show log contributes its rating, but only episode plays contribute
    // TV minutes. Shelf counts are independent of the selected year.
    let totals = record::<Year>(
        "WITH logs AS (
            SELECT l.rating, count(*) AS n,
                   count(*) FILTER (WHERE t.kind = 'movie') AS films,
                   sum(t.runtime_minutes) FILTER (WHERE t.kind = 'movie') AS minutes
            FROM watch_logs l
            JOIN watch_entries e ON e.id = l.entry_id AND e.user_id = l.user_id
            JOIN screen_titles t ON t.id = e.title_id
            WHERE l.user_id = $1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL
              AND l.watched_on BETWEEN $2::text::date AND $3::text::date
            GROUP BY l.rating
         ), plays AS (
            SELECT count(*) AS episodes, sum(ep.runtime_minutes) AS minutes
            FROM watch_entries e
            JOIN watch_episode_plays p ON p.entry_id = e.id AND p.user_id = e.user_id
            JOIN screen_episodes ep ON ep.id = p.episode_id
            WHERE e.user_id = $1 AND e.deleted_at IS NULL AND p.deleted_at IS NULL
              AND p.watched_on BETWEEN $2::text::date AND $3::text::date
         ), statuses AS (
            SELECT status, count(*) AS n FROM watch_entries
            WHERE user_id = $1 AND deleted_at IS NULL GROUP BY status
         )
         SELECT COALESCE(sum(films), 0)::bigint AS films_watched,
                (SELECT episodes FROM plays) AS episodes_watched,
                COALESCE(sum(minutes), 0)::bigint
                    + COALESCE((SELECT minutes FROM plays), 0) AS minutes_watched,
                COALESCE(jsonb_object_agg(rating, n) FILTER (WHERE rating IS NOT NULL),
                         '{}'::jsonb) AS distribution,
                COALESCE((SELECT jsonb_object_agg(status, n) FROM statuses),
                         '{}'::jsonb) AS status_counts
         FROM logs",
    );
    let (films_watched, episodes_watched, minutes_watched, distribution, status_counts) = totals
        .bind(user)
        .bind(format!("{year}-01-01"))
        .bind(format!("{year}-12-31"))
        .fetch_one(pool)
        .await?;
    Ok(Totals {
        films_watched,
        episodes_watched,
        minutes_watched,
        distribution: distribution.0,
        status_counts: status_counts.0,
    })
}

/// How many titles are on each shelf. SQL writes the answer.
pub(crate) async fn counts(pool: &PgPool, user: &str) -> Result<Value, Error> {
    let counts = scalar(
        "SELECT jsonb_build_object(
            'movie', jsonb_build_object(
                'watchlist', count(*) FILTER (WHERE kind = 'movie' AND status = 'watchlist'),
                'watched', count(*) FILTER (WHERE kind = 'movie' AND status = 'watched')
            ),
            'tv', jsonb_build_object(
                'watchlist', count(*) FILTER (WHERE kind = 'tv' AND status = 'watchlist'),
                'watching', count(*) FILTER (WHERE kind = 'tv' AND status = 'watching'),
                'finished', count(*) FILTER (WHERE kind = 'tv' AND status = 'finished'),
                'paused', count(*) FILTER (WHERE kind = 'tv' AND status = 'paused'),
                'dropped', count(*) FILTER (WHERE kind = 'tv' AND status = 'dropped')
            )
        )
        FROM watch_entries WHERE user_id = $1 AND deleted_at IS NULL",
    );
    Ok(counts.bind(user).fetch_one(pool).await?)
}

/// What was watched in each day, week or month of a period. Those with nothing are missing.
pub(crate) async fn watches(
    pool: &PgPool,
    user: &str,
    range: &Range<'_>,
) -> Result<Vec<Watches>, Error> {
    // Show logs contribute stars only. Convert to stars before averaging, unlike
    // the annual /stats route. An unknown runtime still counts as a watch.
    let periods = record::<Period>(
        "WITH events AS (
             SELECT l.watched_on, e.kind, t.runtime_minutes, l.rating, l.rewatch
             FROM watch_logs l
             JOIN watch_entries e ON e.id = l.entry_id AND e.user_id = l.user_id
             JOIN screen_titles t ON t.id = e.title_id
             WHERE l.user_id = $1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL
               AND l.watched_on BETWEEN $2 AND $3
             UNION ALL
             SELECT p.watched_on, 'episode', ep.runtime_minutes, NULL, false
             FROM watch_episode_plays p
             JOIN watch_entries e ON e.id = p.entry_id AND e.user_id = p.user_id
             JOIN screen_episodes ep ON ep.id = p.episode_id
             WHERE p.user_id = $1 AND p.deleted_at IS NULL AND e.deleted_at IS NULL
               AND p.watched_on BETWEEN $2 AND $3
         )
         SELECT date_trunc($4, watched_on::timestamp)::date AS date,
                count(*) FILTER (WHERE kind = 'movie') AS movies,
                count(*) FILTER (WHERE kind = 'episode') AS episodes,
                coalesce(sum(runtime_minutes) FILTER (WHERE kind <> 'tv'), 0) AS minutes,
                count(*) FILTER (WHERE kind = 'movie' AND rewatch) AS rewatches,
                coalesce(sum(rating), 0)::float8 / 2 AS stars, count(rating) AS rated
         FROM events GROUP BY 1",
    );
    let periods = periods
        .bind(user)
        .bind(range.start())
        .bind(range.to)
        .bind(range.interval)
        .fetch_all(pool)
        .await?;
    let watches = |(date, movies, episodes, minutes, rewatches, stars, rated)| Watches {
        date,
        movies,
        episodes,
        minutes,
        rewatches,
        stars,
        rated,
    };
    Ok(periods.into_iter().map(watches).collect())
}

/// Every film, log of a show and episode of these days, in no order.
pub(crate) async fn each(
    pool: &PgPool,
    user: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Watch>, Error> {
    let watches = record::<(NaiveDate, String, Option<i32>, Option<i16>, bool)>(
        "SELECT l.watched_on, e.kind, t.runtime_minutes, l.rating, l.rewatch
         FROM watch_logs l
         JOIN watch_entries e ON e.id=l.entry_id AND e.user_id=l.user_id
         JOIN screen_titles t ON t.id=e.title_id
         WHERE l.user_id=$1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL
           AND l.watched_on BETWEEN $2 AND $3
         UNION ALL
         SELECT p.watched_on, 'episode', ep.runtime_minutes, NULL, false
         FROM watch_episode_plays p
         JOIN watch_entries e ON e.id=p.entry_id AND e.user_id=p.user_id
         JOIN screen_episodes ep ON ep.id=p.episode_id
         WHERE p.user_id=$1 AND p.deleted_at IS NULL AND e.deleted_at IS NULL
           AND p.watched_on BETWEEN $2 AND $3",
    );
    let watches = watches
        .bind(user)
        .bind(from)
        .bind(to)
        .fetch_all(pool)
        .await?;
    let watch = |(date, kind, minutes, rating, rewatch)| Watch {
        date,
        kind,
        minutes,
        rating,
        rewatch,
    };
    Ok(watches.into_iter().map(watch).collect())
}
