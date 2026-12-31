//! Website fitness charts share the mobile workout aggregates, but return
//! unrounded minutes and kilograms, with only the fields for the chosen view.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ApiError, User,
    activity_stats::{CARDIO, STRENGTH, TOPS, Workouts, iso},
    database::PREPARE,
    media_stats::Range,
    nutrition::js_trim,
    pagination::param,
    workout_reads::time_filter,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/analytics/fitness/overview", get(overview))
        .route("/api/analytics/fitness/timeseries", get(timeseries))
        .route("/api/analytics/fitness/tops", get(tops))
}

type Params = Vec<(String, String)>;

fn nonempty<'a>(params: &'a Params, name: &str) -> Option<&'a str> {
    param(params, name).filter(|s| !s.is_empty())
}

fn exercise(params: &Params) -> Option<String> {
    param(params, "exercise")
        .map(|s| s.replace('\0', ""))
        .filter(|s| !s.is_empty())
}

// queryDate also accepts JS-specific dates and local times. Leave those
// and all validation failures to Bun for the original ArkType diagnostics.
pub(crate) fn instant(raw: &str) -> Option<NaiveDateTime> {
    if !("0101-01-01".."9999-01-01").contains(&raw) {
        return None;
    }
    if raw.len() == 10 {
        let day = raw.parse::<NaiveDate>().ok()?;
        return (day.to_string() == raw).then(|| day.and_time(NaiveTime::MIN));
    }
    time_filter(raw)
}

struct Filter {
    from: NaiveDateTime,
    to: NaiveDateTime,
    cardio: bool,
}

impl Filter {
    fn parse(params: &Params) -> Option<Self> {
        let view = nonempty(params, "view").or_else(|| nonempty(params, "provider"));
        Some(Self {
            from: instant(param(params, "from")?)?,
            to: instant(param(params, "to")?)?,
            cardio: match view.unwrap_or("strength") {
                "strength" | "hevy" => false,
                "cardio" | "strava" => true,
                _ => return None,
            },
        })
    }

    async fn rows(
        &self,
        pool: &PgPool,
        owner: &str,
        zone: &str,
        interval: &str,
        exercise: Option<&str>,
    ) -> Result<Vec<Workouts>, sqlx::Error> {
        let mut query = sqlx::query_as::<_, Workouts>(if self.cardio { CARDIO } else { STRENGTH })
            .bind(owner)
            .bind(self.from)
            .bind(self.to)
            .bind(zone)
            .bind(interval);
        if !self.cardio {
            query = query.bind(exercise);
        }
        query.persistent(*PREPARE).fetch_all(pool).await
    }

    // The aggregate row is independent of the viewer's calendar and exercise.
    async fn totals(&self, pool: &PgPool, owner: &str) -> Result<Workouts, sqlx::Error> {
        self.rows(pool, owner, "UTC", "year", None)
            .await?
            .into_iter()
            .find(|row| row.date.is_none())
            .ok_or(sqlx::Error::RowNotFound)
    }
}

async fn overview(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let Some(filter) = Filter::parse(&params) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let row = filter
        .totals(&pool, &user.id)
        .await
        .map_err(|e| ApiError::database(e, "Failed to fetch overview"))?;
    let mut body = json!({
        "total_workouts": row.count,
        "avg_workout_duration_min": row.duration,
        "last_workout_at": row.last_at.map(iso),
    });
    if filter.cardio {
        body["total_distance_m"] = json!(row.distance);
        body["total_elevation_gain_m"] = json!(row.elevation);
        body["avg_moving_time_min"] = json!(row.moving);
    } else {
        body["total_sets"] = json!(row.sets);
        body["total_volume_kg"] = json!(row.volume);
    }
    Ok(Json(body).into_response())
}

// Use the same zone for the inclusive range bounds and workout buckets.
// Hand off aliases and unrecognized zones so Intl can apply its fallbacks.
pub(crate) async fn calendar(
    pool: &PgPool,
    owner: &str,
    from: NaiveDateTime,
    to: NaiveDateTime,
    requested: Option<&str>,
) -> Result<Option<(String, NaiveDate, NaiveDate)>, sqlx::Error> {
    if requested.is_some_and(|z| z.len() > 64 || z.contains('\0')) {
        return Ok(None);
    }
    let server = std::env::var("TZ").ok().filter(|s| !s.is_empty());
    sqlx::query_as(
        "WITH viewer AS (
            SELECT coalesce($2::text, (SELECT nullif(preferences ->> 'timezone','')
                FROM user_preferences WHERE user_id=$1), $3::text, 'UTC') AS zone
         ), valid AS MATERIALIZED (
            SELECT CASE WHEN upper(zone)='UTC' THEN 'UTC'
                   WHEN zone ~* '^(Africa|America|Antarctica|Arctic|Asia|Atlantic|Australia|Europe|Indian|Pacific|Etc)/'
                   THEN (SELECT name FROM pg_timezone_names WHERE lower(name)=lower(zone) LIMIT 1)
                   END AS name FROM viewer
         )
         SELECT name, (($4::timestamp AT TIME ZONE 'UTC') AT TIME ZONE name)::date,
                      (($5::timestamp AT TIME ZONE 'UTC') AT TIME ZONE name)::date
         FROM valid WHERE name IS NOT NULL",
    )
    .bind(owner)
    .bind(requested)
    .bind(server)
    .bind(from)
    .bind(to)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
}

fn series(rows: Vec<Workouts>, mut range: Range<'_>, fill_data: bool, cardio: bool) -> Value {
    let mut buckets: BTreeMap<_, _> = rows
        .into_iter()
        .filter_map(|row| row.date.map(|day| (day, row)))
        .collect();
    let Some(&first) = buckets.keys().next() else {
        return json!([]);
    };
    if fill_data {
        range.from = Some(first);
    }
    let points = range.dates(&buckets).into_iter().map(|date| {
        let row = buckets.remove(&date).unwrap_or_default();
        let mut point = json!({
            "ts": format!("{date} 00:00:00"),
            "workouts": row.count,
            "duration_min": row.duration.unwrap_or_default(),
        });
        if cardio {
            point["distance_m"] = json!(row.distance);
            point["elevation_gain_m"] = json!(row.elevation);
            point["moving_time_min"] = json!(row.moving.unwrap_or_default());
        } else {
            point["volume_kg"] = json!(row.volume);
        }
        point
    });
    Value::Array(points.collect())
}

async fn timeseries(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let Some(filter) = Filter::parse(&params) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let interval = nonempty(&params, "granularity").unwrap_or("day");
    let fill = nonempty(&params, "fill").unwrap_or("range");
    if !matches!(interval, "day" | "week" | "month") || !matches!(fill, "range" | "data") {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let failed = |e| ApiError::database(e, "Failed to fetch timeseries");
    let Some((zone, from, to)) = calendar(
        &pool,
        &user.id,
        filter.from,
        filter.to,
        nonempty(&params, "tz"),
    )
    .await
    .map_err(failed)?
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let range = Range {
        from: Some(from),
        to,
        interval,
    };
    let rows = filter
        .rows(
            &pool,
            &user.id,
            &zone,
            interval,
            exercise(&params).as_deref(),
        )
        .await
        .map_err(failed)?;
    Ok(Json(series(rows, range, fill == "data", filter.cardio)).into_response())
}

// lenientQueryLimit uses parseInt(value, 10), including its numeric prefix.
fn limit(raw: &str) -> i64 {
    let value = js_trim(raw);
    let digits = value
        .strip_prefix('+')
        .unwrap_or(value)
        .bytes()
        .take_while(u8::is_ascii_digit);
    let count = digits.fold(0_i64, |n, digit| (n * 10 + i64::from(digit - b'0')).min(50));
    if count == 0 { 10 } else { count }
}

async fn tops(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let Some(filter) = Filter::parse(&params) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let mut by_volume = Vec::new();
    let mut by_sets = Vec::new();
    let mut histogram = Vec::new();
    if !filter.cardio {
        let failed = |e| ApiError::database(e, "Failed to fetch tops");
        let ranks = sqlx::query_as::<_, (String, Option<f64>, Option<i64>)>(TOPS)
            .bind(&user.id)
            .bind(filter.from)
            .bind(filter.to)
            .bind(exercise(&params))
            .bind(limit(param(&params, "limit").unwrap_or("")))
            .persistent(*PREPARE)
            .fetch_all(&pool)
            .await
            .map_err(failed)?;
        for (name, volume, sets) in ranks {
            if let Some(value) = volume {
                by_volume.push(json!({"exercise":name,"volume_kg":value}));
            } else {
                by_sets.push(json!({"exercise":name,"sets":sets}));
            }
        }
        let totals = filter.totals(&pool, &user.id).await.map_err(failed)?;
        for (bucket, count) in ["0-5", "6-10", "11-15", "16+"]
            .into_iter()
            .zip(totals.histogram)
        {
            histogram.push(json!({"bucket":bucket, "count":count}));
        }
    }
    Ok(Json(json!({
        "top_exercises_by_volume": by_volume,
        "top_exercises_by_sets": by_sets,
        "sets_per_workout": histogram,
    }))
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn website_limits_use_the_number_prefix_and_cap_at_fifty() {
        assert_eq!(limit("\u{feff} +02.5"), 2);
        assert_eq!(limit("1e9"), 1);
        assert_eq!(limit("999999999999999999999"), 50);
        for raw in ["", "-2", "0", "xyz"] {
            assert_eq!(limit(raw), 10);
        }
    }

    #[test]
    fn website_dates_are_utc_at_millisecond_precision_or_deferred() {
        assert_eq!(
            iso(instant("2026-03-08").unwrap()),
            "2026-03-08T00:00:00.000Z"
        );
        assert_eq!(
            iso(instant("2026-03-08T04:30:00.123999Z").unwrap()),
            "2026-03-08T04:30:00.123Z"
        );
        for raw in ["2026-02-29", "2026-03-08T04:30:00", "yesterday"] {
            assert!(instant(raw).is_none());
        }
    }

    #[test]
    fn fill_data_starts_with_the_first_bucket_and_keeps_trailing_zeros() {
        let range = Range {
            from: Some(instant("2026-03-01").unwrap().date()),
            to: instant("2026-03-09").unwrap().date(),
            interval: "day",
        };
        let row = Workouts {
            date: Some(instant("2026-03-08").unwrap().date()),
            count: 1,
            duration: Some(10.125),
            volume: 75.25,
            ..Default::default()
        };
        assert_eq!(
            series(vec![row, Workouts::default()], range, true, false),
            json!([
                {"ts":"2026-03-08 00:00:00","workouts":1,"duration_min":10.125,"volume_kg":75.25},
                {"ts":"2026-03-09 00:00:00","workouts":0,"duration_min":0.0,"volume_kg":0.0}
            ])
        );
    }
}
