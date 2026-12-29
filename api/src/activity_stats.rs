//! Task completions and workouts are UTC instants. Apply the inclusive
//! filters before converting them to the viewer's calendar for the charts.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDate, NaiveDateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{
    ApiError, User,
    database::PREPARE,
    media_stats::Range,
    pagination::{invalid, param},
    workout_reads::time_filter,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/tasks/statistics", get(stats::<false, false>))
        .route("/api/v1/fitness/statistics", get(stats::<true, false>))
}

pub(crate) fn iso(at: NaiveDateTime) -> String {
    at.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

struct Period<'a> {
    from: NaiveDateTime,
    to: NaiveDateTime,
    zone: String,
    calendar: Range<'a>,
}

impl Period<'_> {
    fn dates<T>(&self, buckets: &BTreeMap<NaiveDate, T>) -> Vec<NaiveDate> {
        // Unlike reading charts, a point older than the 1,400-bucket cap
        // still starts the chart, even when all retained buckets are zero.
        Range {
            from: self
                .calendar
                .from
                .or_else(|| buckets.keys().next().copied()),
            ..self.calendar
        }
        .dates(buckets)
    }
}

pub(crate) async fn stats<const FITNESS: bool, const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let view = param(&params, "view").unwrap_or("strength");
    if FITNESS && !matches!(view, "strength" | "cardio") {
        issues.push(json!({"path":"view","message":"view must be one of strength, cardio"}));
    }
    let interval = param(&params, "interval").unwrap_or("week");
    if !matches!(interval, "day" | "week" | "month") {
        issues
            .push(json!({"path":"interval","message":"interval must be one of day, week, month"}));
    }
    let mut time = |name: &str| {
        let raw = param(&params, name)?;
        let at = time_filter(raw);
        if at.is_none() {
            issues.push(json!({"path":name,"message":format!("{name} must be a UTC time such as 2026-12-01T00:00:00.000Z")}));
        }
        at
    };
    let from = time("from");
    let to = time("to").unwrap_or_else(|| {
        // JavaScript dates have millisecond precision, including a default end.
        let now = Utc::now();
        chrono::DateTime::from_timestamp_millis(now.timestamp_millis())
            .unwrap()
            .naive_utc()
    });
    let exercise = param(&params, "exercise").filter(|s| !s.is_empty());
    if FITNESS && exercise.is_some_and(|s| s.encode_utf16().count() > 200 || s.contains('\0')) {
        issues.push(json!({"path":"exercise","message":"exercise must be at most 200 characters"}));
    }

    let (wire, zone) = if DIRECT {
        match crate::due_tasks::mobile_zone(&pool, &user.id, param(&params, "timeZone"))
            .await
            .map_err(ApiError::mobile)?
        {
            Some(z) => z,
            None => {
                issues.push(json!({"path":"timeZone","message":"timeZone must be a name such as Europe/Oslo"}));
                return Ok(invalid(issues));
            }
        }
    } else {
        let zone = match param(&params, "timeZone") {
            Some(z) => z.to_owned(),
            None => sqlx::query_scalar::<_, Option<String>>(
                "SELECT preferences ->> 'timezone' FROM user_preferences WHERE user_id=$1",
            )
            .bind(&user.id)
            .persistent(*PREPARE)
            .fetch_optional(&pool)
            .await
            .map_err(ApiError::mobile)?
            .flatten()
            .or_else(|| std::env::var("TZ").ok())
            .unwrap_or_else(|| "UTC".into()),
        };
        // Leave aliases, offsets, invalid names and obscure Intl-only zones to
        // the original validator. A raw zone is never interpolated into SQL.
        if !zone.eq_ignore_ascii_case("UTC") {
            let region = zone
                .split('/')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if zone.len() > 64
                || zone.contains('\0')
                || !matches!(
                    region.as_str(),
                    "africa"
                        | "america"
                        | "antarctica"
                        | "arctic"
                        | "asia"
                        | "atlantic"
                        | "australia"
                        | "europe"
                        | "indian"
                        | "pacific"
                        | "etc"
                )
                || !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT FROM pg_timezone_names WHERE lower(name)=lower($1))",
                )
                .bind(&zone)
                .persistent(*PREPARE)
                .fetch_one(&pool)
                .await
                .map_err(ApiError::mobile)?
            {
                return Ok(StatusCode::NO_CONTENT.into_response());
            }
        }
        (zone.clone(), zone)
    };
    if !issues.is_empty() {
        return Ok(invalid(issues));
    }
    if !FITNESS && from.is_some_and(|f| f > to) {
        return Ok(invalid(vec![
            json!({"path":"from","message":"from must not be after to"}),
        ]));
    }
    let start = from.unwrap_or_else(|| {
        NaiveDate::from_ymd_opt(1900, 1, 1)
            .unwrap()
            .and_time(chrono::NaiveTime::MIN)
    });
    let (first, last) = sqlx::query_as::<_, (Option<NaiveDate>, NaiveDate)>(
        "SELECT (($1::timestamp AT TIME ZONE 'UTC') AT TIME ZONE $3)::date,
                (($2::timestamp AT TIME ZONE 'UTC') AT TIME ZONE $3)::date",
    )
    .bind(from)
    .bind(to)
    .bind(&zone)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let period = Period {
        from: start,
        to,
        zone,
        calendar: Range {
            from: first,
            to: last,
            interval,
        },
    };
    let mut body = if FITNESS {
        fitness(&pool, &user.id, &period, view, exercise).await
    } else {
        tasks(&pool, &user.id, &period).await
    }
    .map_err(ApiError::mobile)?;
    body["from"] = json!(from.map(iso));
    body["to"] = json!(iso(to));
    body["interval"] = json!(interval);
    body["timeZone"] = json!(wire);
    Ok(Json(body).into_response())
}

async fn tasks(pool: &PgPool, owner: &str, p: &Period<'_>) -> Result<Value, sqlx::Error> {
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
        ORDER BY day, count(*) DESC, project"
    ).bind(owner).bind(p.from).bind(p.to).bind(&p.zone)
    .persistent(*PREPARE).fetch_all(pool).await?;

    let mut buckets = BTreeMap::<NaiveDate, i64>::new();
    let mut projects = Vec::new();
    let (mut completed, mut recurring, mut active, mut best) = (0, 0, 0, 0);
    let mut first = p.calendar.from;
    for (day, project, count, repeating) in rows {
        if let Some(date) = day {
            first.get_or_insert(date);
            completed += count;
            recurring += repeating;
            active += 1;
            best = best.max(count);
            *buckets.entry(p.calendar.align(date)).or_default() += count;
        } else if projects.len() < 8 {
            projects.push(json!({"name":project,"completedCount":count}));
        }
    }
    let span = first.map_or(0, |d| (p.calendar.to - d).num_days() + 1);
    let average = if span > 0 {
        (completed as f64 / span as f64 * 10.0).round() / 10.0
    } else {
        0.0
    };
    let series: Vec<_> = p
        .dates(&buckets)
        .into_iter()
        .map(|date| {
            let count = buckets.get(&date).copied().unwrap_or_default();
            json!({"date":date,"completedCount":count})
        })
        .collect();
    Ok(json!({
        "totals":{"completedCount":completed,"averagePerDay":average,"activeDayCount":active,
                  "bestDayCount":best,"recurringCount":recurring},
        "series":series,"topProjects":projects
    }))
}

#[derive(FromRow, Default)]
pub(crate) struct Workouts {
    pub(crate) date: Option<NaiveDate>,
    pub(crate) count: i64,
    pub(crate) last_at: Option<NaiveDateTime>,
    pub(crate) duration: Option<f64>,
    pub(crate) moving: Option<f64>,
    pub(crate) distance: i64,
    pub(crate) elevation: i64,
    pub(crate) volume: f64,
    pub(crate) sets: i64,
    pub(crate) histogram: Vec<i64>,
}

// The selected exercise changes the series and rankings only. One row per
// workout keeps each duration weighted once, regardless of its set count.
pub(crate) const STRENGTH: &str = "
    WITH lifts AS (
        SELECT a.id, a.start_time, a.duration_sec,
               date_trunc($5, (a.start_time AT TIME ZONE 'UTC') AT TIME ZONE $4)::date AS day,
               count(s.activity_id) FILTER (WHERE s.set_type IS DISTINCT FROM 'warmup') AS sets,
               sum(CASE WHEN s.set_type IS DISTINCT FROM 'warmup'
                    THEN coalesce(s.weight_kg*s.reps,0) ELSE 0 END) AS volume,
               bool_or($6::text IS NULL OR s.exercise_name=$6) AS matches,
               sum(CASE WHEN s.set_type IS DISTINCT FROM 'warmup'
                    AND ($6 IS NULL OR s.exercise_name=$6)
                    THEN coalesce(s.weight_kg*s.reps,0) ELSE 0 END) AS selected
        FROM activities a LEFT JOIN activity_sets s ON a.id=s.activity_id
        WHERE a.user_id=$1 AND a.start_time BETWEEN $2 AND $3
          AND a.status='active' AND a.deleted_at IS NULL AND a.sport='strength'
          AND (a.provider_slug IS NULL OR a.provider_slug='hevy')
        GROUP BY a.id
    )
    SELECT day AS date, count(*) AS count,
           max(start_time) AS last_at,
           (avg(duration_sec)/60.0)::float8 AS duration,
           NULL::float8 AS moving, 0::bigint AS distance, 0::bigint AS elevation,
           sum(selected)::float8 AS volume, 0::bigint AS sets, '{}'::bigint[] AS histogram
    FROM lifts WHERE matches GROUP BY day
    UNION ALL
    SELECT NULL, count(*), max(start_time), avg(duration_sec)::float8/60,
           NULL, 0, 0, coalesce(sum(volume),0)::float8, coalesce(sum(sets),0)::bigint,
           ARRAY[count(*) FILTER (WHERE sets<=5),count(*) FILTER (WHERE sets BETWEEN 6 AND 10),
                 count(*) FILTER (WHERE sets BETWEEN 11 AND 15),count(*) FILTER (WHERE sets>=16)]
    FROM lifts";

pub(crate) const TOPS: &str = "
    WITH exercises AS (
        SELECT s.exercise_name,
               count(*) FILTER (WHERE s.set_type IS DISTINCT FROM 'warmup') AS sets,
               sum(CASE WHEN s.set_type IS DISTINCT FROM 'warmup'
                    THEN coalesce(s.weight_kg*s.reps,0) ELSE 0 END) AS volume
        FROM activities a JOIN activity_sets s ON s.activity_id=a.id
        WHERE a.user_id=$1 AND a.start_time BETWEEN $2 AND $3
          AND a.status='active' AND a.deleted_at IS NULL AND a.sport='strength'
          AND (a.provider_slug IS NULL OR a.provider_slug='hevy')
          AND ($4::text IS NULL OR s.exercise_name=$4)
        GROUP BY s.exercise_name
    )
    (SELECT exercise_name, volume::float8 AS volume, NULL::bigint AS sets FROM exercises
     ORDER BY exercises.volume DESC, exercise_name LIMIT $5)
    UNION ALL
    (SELECT exercise_name, NULL, sets FROM exercises ORDER BY sets DESC, exercise_name LIMIT $5)
    ORDER BY volume DESC NULLS LAST, sets DESC NULLS LAST, exercise_name";

// Summary distances count each activity once. Series and time averages use
// the joined Strava samples, falling back to a manual activity's duration.
pub(crate) const CARDIO: &str = "
    WITH runs AS (
        SELECT a.id, a.start_time,
               date_trunc($5,(a.start_time AT TIME ZONE 'UTC') AT TIME ZONE $4)::date AS day,
               a.distance_m, a.elevation_gain_m,
               coalesce(s.elapsed_time_sec,a.duration_sec) AS elapsed,
               coalesce(s.moving_time_sec,a.duration_sec) AS moving,
               row_number() OVER (PARTITION BY a.id) AS sample
        FROM activities a LEFT JOIN strava_activities s ON s.activity_id=a.id AND s.user_id=a.user_id
        WHERE a.user_id=$1 AND a.start_time BETWEEN $2 AND $3
          AND a.status='active' AND a.deleted_at IS NULL
          AND (a.provider_slug='strava' OR (a.provider_slug IS NULL AND a.sport<>'strength'))
    )
    SELECT day AS date, count(DISTINCT id) AS count, max(start_time) AS last_at,
           CASE WHEN grouping(day)=1 THEN avg(elapsed)::float8/60
                ELSE avg(elapsed/60.0)::float8 END AS duration,
           CASE WHEN grouping(day)=1 THEN avg(moving)::float8/60
                ELSE avg(moving/60.0)::float8 END AS moving,
           coalesce(CASE WHEN grouping(day)=1 THEN sum(distance_m) FILTER (WHERE sample=1)
                ELSE sum(distance_m) END,0) AS distance,
           coalesce(CASE WHEN grouping(day)=1 THEN sum(elevation_gain_m) FILTER (WHERE sample=1)
                ELSE sum(elevation_gain_m) END,0) AS elevation,
           0::float8 AS volume, 0::bigint AS sets, '{}'::bigint[] AS histogram
    FROM runs GROUP BY GROUPING SETS ((day),())";

fn kg(volume: f64) -> f64 {
    (volume * 100.0).round() / 100.0
}

impl Workouts {
    fn values(&self, cardio: bool, totals: bool) -> Value {
        let seconds = |minutes: Option<f64>| {
            minutes
                .or_else(|| (!totals).then_some(0.0))
                .map(|m| (m * 60.0).round() as i64)
        };
        json!({
            "workoutCount":self.count, "volumeKg":(!cardio).then(||kg(self.volume)),
            "distanceMeters":cardio.then_some(self.distance),
            "elevationGainMeters":cardio.then_some(self.elevation),
            "averageDurationSeconds":seconds(self.duration),
            "averageMovingSeconds":if cardio { seconds(self.moving) } else { None }
        })
    }
}

async fn fitness(
    pool: &PgPool,
    owner: &str,
    p: &Period<'_>,
    view: &str,
    exercise: Option<&str>,
) -> Result<Value, sqlx::Error> {
    let cardio = view == "cardio";
    let mut query = sqlx::query_as::<_, Workouts>(if cardio { CARDIO } else { STRENGTH })
        .bind(owner)
        .bind(p.from)
        .bind(p.to)
        .bind(&p.zone)
        .bind(p.calendar.interval);
    if !cardio {
        query = query.bind(exercise);
    }
    let rows = query.persistent(*PREPARE).fetch_all(pool).await?;
    let mut by_sets = Vec::new();
    let mut by_volume = Vec::new();
    if !cardio {
        let ranks = sqlx::query_as::<_, (String, Option<f64>, Option<i64>)>(TOPS)
            .bind(owner)
            .bind(p.from)
            .bind(p.to)
            .bind(exercise)
            .bind(10_i64)
            .persistent(*PREPARE)
            .fetch_all(pool)
            .await?;
        for (name, volume, sets) in ranks {
            if let Some(value) = volume {
                by_volume.push(json!({"name":name,"volumeKg":kg(value)}));
            } else {
                by_sets.push(json!({"name":name,"setCount":sets}));
            }
        }
    }
    let mut buckets = BTreeMap::new();
    let mut totals = Value::Null;
    let mut histogram = Vec::new();
    for row in rows {
        if let Some(date) = row.date {
            buckets.insert(date, row);
        } else {
            totals = row.values(cardio, true);
            totals["setCount"] = json!((!cardio).then_some(row.sets));
            totals["lastWorkoutAt"] = json!(row.last_at.map(iso));
            let ranges = [(0, Some(5)), (6, Some(10)), (11, Some(15)), (16, None)];
            for ((min, max), count) in ranges.into_iter().zip(row.histogram) {
                histogram.push(json!({"minSets":min,"maxSets":max,"workoutCount":count}));
            }
        }
    }
    let mut series = Vec::new();
    if !buckets.is_empty() {
        for date in p.dates(&buckets) {
            let mut point = buckets
                .remove(&date)
                .unwrap_or_default()
                .values(cardio, false);
            point["date"] = json!(date);
            series.push(point);
        }
    }
    Ok(
        json!({"view":view,"totals":totals,"series":series,"topExercisesByVolume":by_volume,
              "topExercisesBySets":by_sets,"setsPerWorkout":histogram}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_buckets_have_zero_seconds_but_empty_totals_are_null() {
        let empty = Workouts::default();
        let strength = empty.values(false, false);
        assert_eq!(strength["averageDurationSeconds"], 0);
        assert!(strength["averageMovingSeconds"].is_null());
        assert!(strength["distanceMeters"].is_null());
        let cardio = empty.values(true, false);
        assert_eq!(cardio["averageMovingSeconds"], 0);
        assert!(cardio["volumeKg"].is_null());
        let totals = empty.values(true, true);
        assert!(totals["averageDurationSeconds"].is_null());
        assert!(totals["averageMovingSeconds"].is_null());
    }

    #[test]
    fn old_workouts_start_a_chart_even_when_they_fall_off_the_end() {
        let start = time_filter("1900-01-01T00:00:00Z").unwrap();
        let end = time_filter("2026-03-01T00:00:00Z").unwrap();
        let period = Period {
            from: start,
            to: end,
            zone: "UTC".into(),
            calendar: Range {
                interval: "day",
                from: None,
                to: end.date(),
            },
        };
        assert!(period.dates(&BTreeMap::<_, i64>::new()).is_empty());
        let dates = period.dates(&BTreeMap::from([(start.date(), 1)]));
        assert_eq!(dates.len(), 1400);
        assert_eq!(dates.last(), Some(&end.date()));
    }
}
