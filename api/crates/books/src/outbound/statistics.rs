//! The shelf and the reading history in numbers, in the database.
use crate::core::statistics::{Begun, Counts, Finish, Interval, Year};
use chrono::NaiveDate;
use kamille_platform::database::{Error, record};
use kamille_shared::stats_period::Range;
use sqlx::PgPool;

pub(crate) async fn counts(pool: &PgPool, user: &str) -> Result<Counts, Error> {
    let counts = record::<(i32, i32, i32, i32, i32)>(
        "SELECT (count(*) FILTER (WHERE status = 'currently_reading'))::int AS reading,
                (count(*) FILTER (WHERE status = 'want_to_read'))::int AS want_to_read,
                (count(*) FILTER (WHERE status = 'read'))::int AS read,
                (count(*) FILTER (WHERE status = 'paused'))::int AS paused,
                (count(*) FILTER (WHERE status = 'did_not_finish'))::int AS did_not_finish
           FROM reading_entries
          WHERE user_id = $1 AND deleted_at IS NULL",
    );
    let (reading, want_to_read, read, paused, did_not_finish) =
        counts.bind(user).fetch_one(pool).await?;
    Ok(Counts {
        reading,
        want_to_read,
        read,
        paused,
        did_not_finish,
    })
}

pub(crate) async fn year(pool: &PgPool, user: &str, year: i32) -> Result<Year, Error> {
    // A reread contributes another finish, page count and rating. Start dates
    // are independent of finishes. The current shelf count is never year-bound.
    let totals = record::<(i32, i64, i64, i64, Option<f64>, i64)>(
        "WITH sessions AS (
             SELECT s.started_on BETWEEN make_date($2, 1, 1) AND make_date($2, 12, 31) AS started,
                    s.finished_on BETWEEN make_date($2, 1, 1) AND make_date($2, 12, 31) AS finished,
                    b.page_count, e.rating
               FROM reading_entries e
               JOIN reading_sessions s ON s.entry_id = e.id AND s.user_id = e.user_id
               JOIN books b ON b.id = e.book_id
              WHERE e.user_id = $1 AND e.deleted_at IS NULL AND s.deleted_at IS NULL
         )
         SELECT $2::int AS year,
                count(*) FILTER (WHERE finished) AS finished_count,
                count(*) FILTER (WHERE started) AS started_count,
                coalesce(sum(page_count) FILTER (WHERE finished), 0) AS page_count,
                avg(rating::float8) FILTER (WHERE finished) AS average_rating,
                (SELECT count(*) FROM reading_entries
                  WHERE user_id = $1 AND deleted_at IS NULL
                    AND status = 'currently_reading') AS reading_count
           FROM sessions",
    );
    let (year, finished_count, started_count, page_count, average_rating, reading_count) =
        totals.bind(user).bind(year).fetch_one(pool).await?;
    Ok(Year {
        year,
        finished_count,
        started_count,
        page_count,
        average_rating,
        reading_count,
    })
}

pub(crate) async fn begun(pool: &PgPool, user: &str, range: &Range<'_>) -> Result<Begun, Error> {
    let begun = record::<(i64, i64)>(
        "SELECT (SELECT count(*) FROM reading_sessions s
                 JOIN reading_entries e ON e.id = s.entry_id AND e.user_id = s.user_id
                 WHERE s.user_id = $1 AND s.deleted_at IS NULL AND e.deleted_at IS NULL
                   AND s.started_on BETWEEN $2 AND $3),
                (SELECT count(*) FROM reading_entries WHERE user_id = $1
                   AND deleted_at IS NULL AND status = 'currently_reading')",
    );
    let (started, reading) = begun
        .bind(user)
        .bind(range.start())
        .bind(range.to)
        .fetch_one(pool)
        .await?;
    Ok(Begun { started, reading })
}

pub(crate) async fn intervals(
    pool: &PgPool,
    user: &str,
    range: &Range<'_>,
) -> Result<Vec<Interval>, Error> {
    let rows = record::<(NaiveDate, i64, i64, f64, i64)>(
        "SELECT date_trunc($4, s.finished_on::timestamp)::date AS date,
                count(*) AS finished, coalesce(sum(b.page_count), 0) AS pages,
                coalesce(sum(e.rating), 0)::float8 AS stars, count(e.rating) AS rated
         FROM reading_sessions s
         JOIN reading_entries e ON e.id = s.entry_id AND e.user_id = s.user_id
         JOIN books b ON b.id = e.book_id
         WHERE s.user_id = $1 AND s.deleted_at IS NULL AND e.deleted_at IS NULL
           AND s.finished_on BETWEEN $2 AND $3
         GROUP BY 1",
    )
    .bind(user)
    .bind(range.start())
    .bind(range.to)
    .bind(range.interval)
    .fetch_all(pool)
    .await?;
    let rows = rows.into_iter();
    Ok(rows
        .map(|(date, finished, pages, stars, rated)| Interval {
            date,
            finished,
            pages,
            stars,
            rated,
        })
        .collect())
}

pub(crate) async fn finishes(
    pool: &PgPool,
    user: &str,
    range: &Range<'_>,
) -> Result<Vec<Finish>, Error> {
    let rows = record::<(NaiveDate, Option<i32>, Option<f64>)>(
        "SELECT s.finished_on, b.page_count, e.rating::float8
         FROM reading_sessions s
         JOIN reading_entries e ON e.id=s.entry_id AND e.user_id=s.user_id
         JOIN books b ON b.id=e.book_id
         WHERE s.user_id=$1 AND s.deleted_at IS NULL AND e.deleted_at IS NULL
           AND s.finished_on BETWEEN $2 AND $3
         ORDER BY s.finished_on",
    )
    .bind(user)
    .bind(range.start())
    .bind(range.to)
    .fetch_all(pool)
    .await?;
    let rows = rows.into_iter();
    Ok(rows
        .map(|(on, pages, rating)| Finish { on, pages, rating })
        .collect())
}
