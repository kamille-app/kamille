//! The app's charts of workouts.
use std::collections::BTreeMap;

use axum::{
    Extension, Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{
    ApiError, User,
    chart_period::{self, Period},
    database::PREPARE,
    iso,
    pagination::param,
};

pub(crate) async fn stats(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let view = param(&params, "view").unwrap_or("strength");
    if !matches!(view, "strength" | "cardio") {
        issues.push(json!({"path":"view","message":"view must be one of strength, cardio"}));
    }
    let exercise = param(&params, "exercise").filter(|s| !s.is_empty());
    let later = exercise
        .is_some_and(|s| s.encode_utf16().count() > 200 || s.contains('\0'))
        .then(|| json!({"path":"exercise","message":"exercise must be at most 200 characters"}));
    let period = match chart_period::read(&pool, &user, &params, issues, later, false).await? {
        Ok(period) => period,
        Err(refused) => return Ok(refused),
    };
    let mut body = fitness(&pool, &user.id, &period, view, exercise)
        .await
        .map_err(ApiError::mobile)?;
    period.name(&mut body);
    Ok(Json(body).into_response())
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
}
