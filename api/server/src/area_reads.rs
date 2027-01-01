//! Non-workout charts use the viewer's local calendar. Only task completions
//! are filtered by instant; the other diaries store the day itself.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{
    ApiError, User, database::PREPARE, pagination::param, stats_period::Range,
    web_analytics::instant,
};
use kamille_platform::zones;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/analytics/areas", get(areas))
}

async fn areas(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let get = |name| param(&params, name).filter(|s| !s.is_empty());
    let (Some(area), Some(from), Some(to)) = (
        get("area"),
        get("from").and_then(instant),
        get("to").and_then(instant),
    ) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let interval = get("granularity").unwrap_or("day");
    let fill = get("fill").unwrap_or("range");
    if !matches!(interval, "day" | "week" | "month") || !matches!(fill, "range" | "data") {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let failed = |e| ApiError::database(e, "Failed to load analytics");
    let owner = &user.id;
    let Some((zone, start, end)) = zones::days_of(&pool, owner, from, to, get("tz"))
        .await
        .map_err(failed)?
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let chart = Chart {
        range: Range {
            interval,
            from: Some(start),
            to: end,
        },
        fill_data: fill == "data",
    };
    let body = match area {
        "nutrition" => nutrition(&pool, owner, &chart).await,
        "recovery" => recovery(&pool, owner, &chart).await,
        "reading" => reading(&pool, owner, &chart).await,
        "watching" => watching(&pool, owner, &chart).await,
        "tasks" => tasks(&pool, owner, &chart, from, to, &zone).await,
        _ => return Ok(StatusCode::NO_CONTENT.into_response()),
    }
    .map_err(failed)?;
    Ok(Json(body).into_response())
}

struct Chart<'a> {
    range: Range<'a>,
    fill_data: bool,
}

impl Chart<'_> {
    fn series<T: Default>(
        &self,
        mut buckets: BTreeMap<NaiveDate, T>,
        values: impl Fn(T) -> Value,
    ) -> Vec<Value> {
        let mut range = Range { ..self.range };
        // fill=data only trims leading gaps when a first point exists.
        // Keep a bounded start even when all points fall outside the cap.
        if self.fill_data
            && let Some(&first) = buckets.keys().next()
        {
            range.from = Some(first);
        }
        range
            .dates(&buckets)
            .into_iter()
            .map(|date| {
                let row = buckets.remove(&date).unwrap_or_default();
                json!({"ts": format!("{date} 00:00:00"), "values": values(row)})
            })
            .collect()
    }
}

#[derive(Default)]
struct Mean {
    sum: f64,
    count: usize,
}

impl Mean {
    fn add(&mut self, value: Option<f64>) {
        if let Some(value) = value.filter(|v| v.is_finite()) {
            self.sum += value;
            self.count += 1;
        }
    }

    fn value(&self) -> Option<f64> {
        (self.count > 0).then(|| {
            let n = self.sum / self.count as f64 * 100.0;
            // Math.round breaks ties toward positive infinity.
            (if n.fract() == -0.5 {
                n.ceil()
            } else {
                n.round()
            }) / 100.0
        })
    }
}

#[derive(Default)]
struct Food {
    days: usize,
    calories: Mean,
    protein: Mean,
}

async fn nutrition(pool: &PgPool, owner: &str, chart: &Chart<'_>) -> Result<Value, sqlx::Error> {
    let range = &chart.range;
    let rows = sqlx::query_as::<_, (NaiveDate, f64, f64, f64, f64)>(
        "SELECT e.local_date, sum(e.calories_kcal)::float8, sum(e.protein_g)::float8,
                sum(e.carbs_g)::float8, sum(e.fat_g)::float8
           FROM nutrition_log_entries e
           LEFT JOIN nutrition_days d ON d.user_id=e.user_id AND d.local_date=e.local_date
          WHERE e.user_id=$1 AND e.deleted_at IS NULL AND e.local_date BETWEEN $2 AND $3
            AND d.status IS DISTINCT FROM 'incomplete'
          GROUP BY e.local_date ORDER BY e.local_date",
    )
    .bind(owner)
    .bind(range.start())
    .bind(range.to)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?;

    let mut buckets = BTreeMap::<_, Food>::new();
    let mut total = Food::default();
    let mut carbs = Mean::default();
    let mut fat = Mean::default();
    for (date, kcal, protein, carbs_g, fat_g) in rows {
        for bucket in [&mut total, buckets.entry(range.align(date)).or_default()] {
            bucket.days += 1;
            bucket.calories.add(Some(kcal));
            bucket.protein.add(Some(protein));
        }
        carbs.add(Some(carbs_g));
        fat.add(Some(fat_g));
    }
    let series = chart.series(buckets, |b| {
        json!({
            "calories": b.calories.value(), "protein_g": b.protein.value(), "days_logged": b.days
        })
    });
    Ok(json!({
        "area": "nutrition", "hasData": total.days > 0, "series": series,
        "kpis": {"days_logged": total.days, "avg_calories": total.calories.value(),
                 "avg_protein_g": total.protein.value(), "avg_carbs_g": carbs.value(), "avg_fat_g": fat.value()}
    }))
}

#[derive(Default)]
struct Health {
    recovery: Mean,
    sleep: Mean,
    hrv: Mean,
    resting_hr: Mean,
    strain: Mean,
    steps: Mean,
}

#[derive(FromRow)]
struct Cycle {
    local_date: NaiveDate,
    recovery_score: Option<i32>,
    hrv_rmssd: Option<f64>,
    resting_hr: Option<i32>,
    strain: Option<f64>,
    step_count: Option<i32>,
    asleep_ms: Option<i64>,
}

async fn recovery(pool: &PgPool, owner: &str, chart: &Chart<'_>) -> Result<Value, sqlx::Error> {
    let range = &chart.range;
    // Each recorded cycle contributes, even if the integration is disconnected.
    let rows = sqlx::query_as::<_, Cycle>(
        "SELECT local_date, recovery_score, hrv_rmssd::float8, resting_hr, strain::float8, step_count,
                nullif(coalesce(light_milli,0)::bigint + coalesce(slow_wave_milli,0)
                     + coalesce(rem_milli,0), 0) AS asleep_ms
           FROM whoop_cycles WHERE user_id=$1 AND local_date BETWEEN $2 AND $3
          ORDER BY local_date",
    ).bind(owner).bind(range.start()).bind(range.to).persistent(*PREPARE).fetch_all(pool).await?;
    let mut buckets = BTreeMap::<_, Health>::new();
    let mut total = Health::default();
    for row in rows {
        let bucket = buckets.entry(range.align(row.local_date)).or_default();
        for b in [&mut total, bucket] {
            b.recovery.add(row.recovery_score.map(f64::from));
            b.hrv.add(row.hrv_rmssd);
            b.resting_hr.add(row.resting_hr.map(f64::from));
            b.strain.add(row.strain);
            b.steps.add(row.step_count.map(f64::from));
            b.sleep.add(row.asleep_ms.map(|ms| ms as f64 / 3_600_000.0));
        }
    }
    let has_data = !buckets.is_empty();
    let series = chart.series(buckets, |b| {
        json!({
            "recovery": b.recovery.value(), "sleep_hours": b.sleep.value(), "hrv_ms": b.hrv.value(),
            "resting_hr": b.resting_hr.value(), "strain": b.strain.value(), "steps": b.steps.value()
        })
    });
    Ok(json!({
        "area": "recovery", "hasData": has_data, "series": series,
        "kpis": {"avg_recovery": total.recovery.value(), "avg_sleep_hours": total.sleep.value(),
                 "avg_hrv_ms": total.hrv.value(), "avg_resting_hr": total.resting_hr.value(),
                 "avg_strain": total.strain.value()}
    }))
}

async fn reading(pool: &PgPool, owner: &str, chart: &Chart<'_>) -> Result<Value, sqlx::Error> {
    let range = &chart.range;
    let (started, current): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM reading_sessions s
                 JOIN reading_entries e ON e.id=s.entry_id AND e.user_id=s.user_id
                 WHERE s.user_id=$1 AND s.deleted_at IS NULL AND e.deleted_at IS NULL
                   AND s.started_on BETWEEN $2 AND $3),
                (SELECT count(*) FROM reading_entries WHERE user_id=$1
                   AND deleted_at IS NULL AND status='currently_reading')",
    )
    .bind(owner)
    .bind(range.start())
    .bind(range.to)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await?;
    let rows = sqlx::query_as::<_, (NaiveDate, Option<i32>, Option<f64>)>(
        "SELECT s.finished_on, b.page_count, e.rating::float8
         FROM reading_sessions s
         JOIN reading_entries e ON e.id=s.entry_id AND e.user_id=s.user_id
         JOIN books b ON b.id=e.book_id
         WHERE s.user_id=$1 AND s.deleted_at IS NULL AND e.deleted_at IS NULL
           AND s.finished_on BETWEEN $2 AND $3
         ORDER BY s.finished_on",
    )
    .bind(owner)
    .bind(range.start())
    .bind(range.to)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?;

    let mut buckets = BTreeMap::<_, (usize, i64)>::new();
    let finished = rows.len();
    let mut pages = 0_i64;
    let mut stars = Mean::default();
    for (date, length, rating) in rows {
        let length = i64::from(length.unwrap_or_default());
        pages += length;
        stars.add(rating);
        let bucket = buckets.entry(range.align(date)).or_default();
        bucket.0 += 1;
        bucket.1 += length;
    }
    let series = chart.series(
        buckets,
        |(books, pages)| json!({"books_finished": books, "pages_finished": pages}),
    );
    Ok(json!({
        "area": "reading", "hasData": finished > 0 || started > 0, "series": series,
        "kpis": {"books_finished": finished, "pages_finished": pages, "avg_rating": stars.value(),
                 "books_started": started, "reading_now": current}
    }))
}

#[derive(Default)]
struct Watches {
    films: usize,
    episodes: usize,
    hours: f64,
}

async fn watching(pool: &PgPool, owner: &str, chart: &Chart<'_>) -> Result<Value, sqlx::Error> {
    let range = &chart.range;
    let rows = sqlx::query_as::<_, (NaiveDate, String, Option<i32>, Option<i16>, bool)>(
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
    )
    .bind(owner)
    .bind(range.start())
    .bind(range.to)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?;

    let has_data = !rows.is_empty();
    let mut buckets = BTreeMap::<_, Watches>::new();
    let mut total = Watches::default();
    let mut stars = Mean::default();
    let mut rewatches = 0;
    for (date, kind, minutes, rating, rewatch) in rows {
        stars.add(rating.map(|n| f64::from(n) / 2.0));
        // A show log affects hasData and ratings, but never starts the series.
        if kind == "tv" {
            continue;
        }
        if kind == "movie" && rewatch {
            rewatches += 1;
        }
        for b in [&mut total, buckets.entry(range.align(date)).or_default()] {
            if kind == "movie" {
                b.films += 1;
            } else {
                b.episodes += 1;
            }
            b.hours += f64::from(minutes.unwrap_or_default()) / 60.0;
        }
    }
    let series = chart.series(buckets, |b| {
        json!({
            "films": b.films, "episodes": b.episodes, "hours": (b.hours * 100.0).round() / 100.0
        })
    });
    Ok(json!({
        "area": "watching", "hasData": has_data, "series": series,
        "kpis": {"films_watched": total.films, "episodes_watched": total.episodes,
                 "hours_watched": (total.hours * 10.0).round() / 10.0,
                 "avg_rating": stars.value(), "rewatches": rewatches}
    }))
}

async fn tasks(
    pool: &PgPool,
    owner: &str,
    chart: &Chart<'_>,
    from: NaiveDateTime,
    to: NaiveDateTime,
    zone: &str,
) -> Result<Value, sqlx::Error> {
    let rows = sqlx::query_as::<_, (Option<NaiveDate>, Option<String>, i64, i64)>(
        "WITH completions AS (
            SELECT ((c.completed_at AT TIME ZONE 'UTC') AT TIME ZONE $4)::date AS day,
                   CASE WHEN p.is_inbox THEN 'Inbox' ELSE coalesce(p.name,'No project') END AS project,
                   c.closed
            FROM task_completions c
            JOIN tasks t ON t.id=c.task_id AND t.user_id=c.user_id
            LEFT JOIN task_projects p ON p.id=t.project_id AND p.user_id=t.user_id
            WHERE c.user_id=$1 AND c.undone_at IS NULL AND c.parent_completion_id IS NULL
              AND t.deleted_at IS NULL AND c.completed_at BETWEEN $2 AND $3
        )
        SELECT day, project, count(*), count(*) FILTER (WHERE NOT closed)
        FROM completions GROUP BY GROUPING SETS ((day),(project))
        ORDER BY day, count(*) DESC, project",
    ).bind(owner).bind(from).bind(to).bind(zone).persistent(*PREPARE).fetch_all(pool).await?;

    let mut buckets = BTreeMap::<NaiveDate, i64>::new();
    let mut top = Vec::new();
    let (mut completed, mut recurring, mut active, mut best) = (0, 0, 0, 0);
    let mut first = None;
    for (day, project, count, repeating) in rows {
        if let Some(date) = day {
            first.get_or_insert(date);
            completed += count;
            recurring += repeating;
            active += 1;
            best = best.max(count);
            *buckets.entry(chart.range.align(date)).or_default() += count;
        } else if top.len() < 8 {
            top.push(json!({"label":project,"count":count}));
        }
    }
    // Use the first actual day for the average, not its Monday or month start.
    let start = first
        .filter(|_| chart.fill_data)
        .unwrap_or_else(|| chart.range.start());
    let span = (chart.range.to - start).num_days() + 1;
    let average = (span > 0).then(|| (completed as f64 / span as f64 * 10.0).round() / 10.0);
    let series = chart.series(buckets, |count| json!({"completed": count}));
    Ok(json!({
        "area": "tasks", "hasData": completed > 0, "series": series, "top": top,
        "kpis": {"completed": completed, "avg_per_day": average, "active_days": active,
                 "best_day": best, "recurring": recurring}
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_data_keeps_empty_and_capped_ranges() {
        let start = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
        let mut chart = Chart {
            range: Range {
                interval: "day",
                from: Some(start),
                to: start.succ_opt().unwrap(),
            },
            fill_data: true,
        };
        let values = |n: i64| json!({"completed": n});
        assert_eq!(chart.series(BTreeMap::new(), values).len(), 2);
        assert_eq!(
            chart
                .series(BTreeMap::from([(chart.range.to, 1)]), values)
                .len(),
            1
        );
        chart.range.to = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let points = chart.series(BTreeMap::from([(start, 1)]), values);
        assert_eq!(points.len(), 1400);
        assert!(points.iter().all(|p| p["values"]["completed"] == 0));
    }

    #[test]
    fn means_skip_missing_values_and_keep_zero() {
        let mut mean = Mean::default();
        mean.add(None);
        assert_eq!(mean.value(), None);
        mean.add(Some(0.0));
        mean.add(Some(-0.25));
        assert_eq!(mean.value(), Some(-0.12));
    }
}
