//! Mobile Whoop data is visible only to the owner. A day is the one the person
//! woke up on. It shows the last cycle that has a value, whereas Recovery
//! statistics include every cycle.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

pub(crate) use kamille_platform::origin::app_origin;

use crate::{
    ApiError, User, js_trim,
    pagination::{invalid, param},
    stats_range,
};
use kamille_platform::connections;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/health/days", get(list))
        .route("/api/v1/health/days/{date}", get(detail))
        .route("/api/v1/health/statistics", get(statistics))
}

fn iso(time: NaiveDateTime) -> String {
    time.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

// Leave provider seeding and sync error presentation with Bun. The restricted
// view exposes neither the stored error nor any provider identifiers or keys.
async fn connection(pool: &PgPool, user: &str, _native: bool) -> Result<Option<Value>, ApiError> {
    if _native {
        let whoop = connections::connections(pool, user, &["whoop"])
            .await
            .map_err(ApiError::mobile)?;
        return whoop
            .first()
            .map(|w| Some(w.brief()))
            .ok_or(ApiError::Mobile);
    }
    let Some(whoop) = connections::provider(pool, "whoop")
        .await
        .map_err(ApiError::mobile)?
    else {
        return Ok(None);
    };
    let row = sqlx::query_as::<_, (Option<String>, Option<NaiveDateTime>, bool)>(
        "SELECT status, last_synced_at, needs_bun FROM public.kamille_api_mobile_whoop
          WHERE user_id = $1",
    )
    .bind(user)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::mobile)?;
    let (status, synced, false) = row.unwrap_or_default() else {
        return Ok(None);
    };
    let (name, enabled) = (whoop.display_name, whoop.enabled);
    let (state, last_sync, error) = match (enabled, status.as_deref()) {
        (false, _) => ("unavailable", None, None),
        (_, Some("connected")) => ("connected", synced, None),
        (_, Some("error")) => (
            "needs_reconnect",
            synced,
            Some(format!("{name} needs to be reconnected.")),
        ),
        _ => ("not_connected", None, None),
    };
    Ok(Some(json!({
        "service":"whoop", "name":name, "state":state, "lastSyncedAt": last_sync.map(iso),
        "error":error, "manageUrl":format!("{}/dashboard/integrations#whoop", app_origin())
    })))
}

fn encode(date: NaiveDate) -> String {
    URL_SAFE_NO_PAD.encode(json!(["health-days", date]).to_string())
}

fn decode(raw: &str) -> Option<NaiveDate> {
    let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [_, value]: [String; 2] = serde_json::from_slice(&bytes).ok()?;
    // A cursor must be canonical. Unlike address dates it has no 1900–2100
    // bound, but years 00–99 fail the reference Date.UTC calendar check.
    let date = value.parse().ok()?;
    (value.len() == 10 && !value.starts_with("00") && encode(date) == raw).then_some(date)
}

async fn list(
    native: Option<Extension<crate::exercise_reads::NativeFitness>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = vec![];
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let before = cursor.and_then(decode);
    if cursor.is_some() && before.is_none() {
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };
    let Some(connection) = connection(&pool, &user.id, native.is_some()).await? else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let mut rows = cycles(&pool, &user.id, before, None, limit as i64 + 1).await?;
    let next = (rows.len() > limit).then(|| encode(rows[limit - 1].local_date));
    rows.truncate(limit);
    let Some(items) = rows
        .iter()
        .map(|row| row.present(false, native.is_some()))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(Json(json!({"connection":connection,"items":items,"nextCursor":next})).into_response())
}

async fn detail(
    native: Option<Extension<crate::exercise_reads::NativeFitness>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(date) = raw.parse::<NaiveDate>().ok().filter(|date| {
        ("1900-01-01"..="2100-12-31").contains(&raw.as_str()) && date.to_string() == raw
    }) else {
        return Ok(invalid(vec![
            json!({"path":"date","message":"date must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31"}),
        ]));
    };
    let Some(connection) = connection(&pool, &user.id, native.is_some()).await? else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let rows = cycles(&pool, &user.id, None, Some(date), 1).await?;
    let day = match rows.first() {
        None => Value::Null,
        Some(row) => match row.present(true, native.is_some()) {
            Some(day) => day,
            None => return Ok(StatusCode::NO_CONTENT.into_response()),
        },
    };
    Ok(Json(json!({"connection":connection,"day":day})).into_response())
}

#[derive(FromRow)]
struct Cycle {
    local_date: NaiveDate,
    start_time: NaiveDateTime,
    end_time: Option<NaiveDateTime>,
    strain_state: String,
    strain: Option<f64>,
    kilojoule: Option<f64>,
    avg_hr: Option<i32>,
    max_hr: Option<i32>,
    step_count: Option<i32>,
    sleep_state: Option<String>,
    sleep_start: Option<NaiveDateTime>,
    sleep_end: Option<NaiveDateTime>,
    performance: Option<f64>,
    consistency: Option<f64>,
    efficiency: Option<f64>,
    respiratory_rate: Option<f64>,
    in_bed_milli: Option<i32>,
    awake_milli: Option<i32>,
    light_milli: Option<i32>,
    slow_wave_milli: Option<i32>,
    rem_milli: Option<i32>,
    disturbance_count: Option<i32>,
    recovery_state: Option<String>,
    recovery_score: Option<i32>,
    resting_hr: Option<i32>,
    hrv_rmssd: Option<f64>,
    naps: Value,
    workouts: Value,
}

async fn cycles(
    pool: &PgPool,
    user: &str,
    before: Option<NaiveDate>,
    date: Option<NaiveDate>,
    limit: i64,
) -> Result<Vec<Cycle>, ApiError> {
    sqlx::query_as(
        "SELECT DISTINCT ON (local_date) local_date, start_time, end_time, strain_state,
                strain::float8, kilojoule::float8, avg_hr, max_hr, step_count, sleep_state,
                sleep_start, sleep_end, performance::float8, consistency::float8, efficiency::float8,
                respiratory_rate::float8, in_bed_milli, awake_milli, light_milli, slow_wave_milli,
                rem_milli, disturbance_count, recovery_state, recovery_score, resting_hr,
                hrv_rmssd::float8, naps, workouts
           FROM whoop_cycles WHERE user_id = $1
            AND ($2::date IS NULL OR local_date < $2)
            AND ($3::date IS NULL OR local_date = $3)
          ORDER BY local_date DESC,
                coalesce(recovery_score,strain,hrv_rmssd,resting_hr,performance,step_count) IS NULL,
                start_time DESC, id LIMIT $4",
    )
    .bind(user)
    .bind(before)
    .bind(date)
    .bind(limit)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
    .map_err(ApiError::mobile)
}

// Math.round resolves negative halves toward positive infinity.
fn round(n: f64) -> f64 {
    if n.fract() == -0.5 {
        n.ceil()
    } else {
        n.round()
    }
}

fn tenth(value: f64) -> f64 {
    round(value * 10.0) / 10.0
}

fn seconds(ms: i32) -> i64 {
    round(f64::from(ms) / 1000.0) as i64
}

fn asleep(in_bed: i32, awake: Option<i32>) -> Option<i64> {
    let mut ms = i64::from(in_bed);
    if let Some(awake) = awake {
        ms = (ms - i64::from(awake)).max(0);
    }
    let minutes = round(ms as f64 / 60_000.0) as i64;
    (minutes >= 0).then_some(minutes * 60)
}

fn state(value: &str) -> String {
    match value {
        "PENDING_SCORE" => "pending".into(),
        _ => value.to_lowercase(),
    }
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|v| !v.is_empty())
}

fn events(stored: &Value) -> impl Iterator<Item = (&str, &Value)> {
    stored
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| Some((text(&item["start"])?, item)))
}

fn utc(stamp: &str, native: bool) -> Option<String> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|t| iso(t.naive_utc()))
        .or_else(|| {
            if !native {
                return None;
            }
            let date = stamp.parse::<NaiveDate>().ok()?.and_hms_opt(0, 0, 0)?;
            Some(iso(date))
        })
}

/// Whether the app lists this workout: only one that says when it began.
pub(crate) fn listed(workout: &Value) -> bool {
    text(&workout["start"]).is_some_and(|start| utc(start, true).is_some())
}

// Older provider payloads may have timestamps accepted only by JS Date.
// Let Bun interpret those. Never forward raw provider JSON.
fn timeline(stored: &Value, workouts: bool, native: bool) -> Option<Vec<Value>> {
    let utc = |stamp: &str| utc(stamp, native);
    let mut items = vec![];
    for (start, item) in events(stored) {
        let Some(start) = utc(start) else {
            if native {
                continue;
            }
            return None;
        };
        let end = match text(&item["end"]) {
            Some(end) if native => utc(end),
            Some(end) => Some(utc(end)?),
            None => None,
        };
        let mut event = json!({"startedAt":start, "endedAt":end});
        if workouts {
            event["sport"] = json!(text(&item["sportName"]).unwrap_or("workout"));
            let strain = &item["strain"];
            let value = strain
                .as_f64()
                .or_else(|| js_trim(strain.as_str()?).parse().ok());
            event["strain"] = json!(
                value
                    .filter(|n| n.is_finite())
                    .map(|v| round(v * 100.0) / 100.0)
            );
        }
        items.push(event);
    }
    items.sort_by(|a, b| a["startedAt"].as_str().cmp(&b["startedAt"].as_str()));
    Some(items)
}

impl Cycle {
    fn present(&self, detail: bool, native: bool) -> Option<Value> {
        let mut day = json!({
            "date":self.local_date, "isInProgress":self.end_time.is_none(),
            "recoveryPercent":self.recovery_score, "recoveryState":self.recovery_state.as_deref().map(state),
            "restingHeartRateBpm":self.resting_hr, "hrvMilliseconds":self.hrv_rmssd.map(tenth),
            "sleepPerformancePercent":self.performance.filter(|n| *n >= 0.0),
            "sleepState":self.sleep_state.as_deref().map(state),
            "sleepSeconds":self.in_bed_milli.and_then(|bed| asleep(bed,self.awake_milli)),
            "inBedSeconds":self.in_bed_milli.map(seconds), "strain":self.strain,
            "strainState":state(&self.strain_state), "stepCount":self.step_count.filter(|n| *n >= 0),
            "burnedKcal":self.kilojoule.map(|n| round(n / 4.184)).filter(|n| *n >= 0.0),
            "napCount":events(&self.naps).count(), "workouts":timeline(&self.workouts, true,native)?,
        });
        if detail {
            day["startedAt"] = json!(iso(self.start_time));
            day["endedAt"] = json!(self.end_time.map(iso));
            day["averageHeartRateBpm"] = json!(self.avg_hr);
            day["maxHeartRateBpm"] = json!(self.max_hr);
            day["sleep"] = json!(self.sleep_state.as_ref().map(|_| json!({
                "startedAt":self.sleep_start.map(iso), "endedAt":self.sleep_end.map(iso),
                "awakeSeconds":self.awake_milli.map(seconds), "lightSeconds":self.light_milli.map(seconds),
                "deepSeconds":self.slow_wave_milli.map(seconds), "remSeconds":self.rem_milli.map(seconds),
                "efficiencyPercent":self.efficiency.map(tenth), "consistencyPercent":self.consistency.map(tenth),
                "disturbanceCount":self.disturbance_count, "breathsPerMinute":self.respiratory_rate.map(tenth),
            })));
            day["naps"] = Value::Array(timeline(&self.naps, false, native)?);
        }
        Some(day)
    }
}

#[derive(Default)]
struct Mean {
    sum: f64,
    count: usize,
}

impl Mean {
    fn add(&mut self, value: Option<f64>) {
        if let Some(n) = value.filter(|n| n.is_finite()) {
            self.sum += n;
            self.count += 1;
        }
    }

    fn value(&self) -> Option<f64> {
        (self.count > 0).then(|| round(self.sum / self.count as f64 * 100.0) / 100.0)
    }
}

#[derive(FromRow)]
struct Recovery {
    local_date: NaiveDate,
    recovery_score: Option<i32>,
    hrv_rmssd: Option<f64>,
    resting_hr: Option<i32>,
    strain: Option<f64>,
    step_count: Option<i32>,
    asleep_ms: Option<i64>,
}

#[derive(Default)]
struct Bucket {
    recovery: Mean,
    sleep_hours: Mean,
    hrv: Mean,
    resting_hr: Mean,
    strain: Mean,
    steps: Mean,
}

impl Bucket {
    fn add(&mut self, row: &Recovery) {
        self.recovery.add(row.recovery_score.map(f64::from));
        self.hrv.add(row.hrv_rmssd);
        self.resting_hr.add(row.resting_hr.map(f64::from));
        self.strain.add(row.strain);
        self.steps.add(row.step_count.map(f64::from));
        self.sleep_hours
            .add(row.asleep_ms.map(|ms| ms as f64 / 3_600_000.0));
    }

    fn present(&self, date: Option<NaiveDate>) -> Value {
        // Analytics rounds the mean in hours before mobile converts it to seconds.
        let mut result = json!({
            "averageRecoveryPercent": self.recovery.value(),
            "averageSleepSeconds": self.sleep_hours.value().map(|h| round(h * 3600.0)),
            "averageHrvMilliseconds": self.hrv.value(),
            "averageRestingHeartRateBpm": self.resting_hr.value(),
            "averageStrain": self.strain.value(),
        });
        if let Some(date) = date {
            result["date"] = json!(date);
            result["averageStepCount"] = json!(self.steps.value().map(round));
        }
        result
    }

    fn has_data(&self) -> bool {
        [
            &self.recovery,
            &self.sleep_hours,
            &self.hrv,
            &self.resting_hr,
            &self.strain,
            &self.steps,
        ]
        .into_iter()
        .any(|mean| mean.value().is_some_and(|v| v != 0.0))
    }
}

async fn statistics(
    native: Option<Extension<crate::exercise_reads::NativeFitness>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let range = match stats_range(&pool, &user.id, &params).await {
        Ok(range) => range,
        Err(response) => return Ok(response),
    };
    let Some(connection) = connection(&pool, &user.id, native.is_some()).await? else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    // The chart uses the sum of recorded sleep stages, not the day card's
    // in-bed duration. Zero recorded time contributes no sleep observation.
    let rows = sqlx::query_as::<_, Recovery>(
        "SELECT local_date, recovery_score, hrv_rmssd::float8, resting_hr, strain::float8, step_count,
                nullif(coalesce(light_milli, 0)::bigint + coalesce(slow_wave_milli, 0)
                     + coalesce(rem_milli, 0), 0) AS asleep_ms
           FROM whoop_cycles WHERE user_id = $1 AND local_date BETWEEN $2 AND $3
          ORDER BY local_date",
    )
    .bind(&user.id)
    .bind(range.start())
    .bind(range.to)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let mut totals = Bucket::default();
    let mut buckets = BTreeMap::<_, Bucket>::new();
    for row in rows {
        totals.add(&row);
        buckets
            .entry(range.align(row.local_date))
            .or_default()
            .add(&row);
    }
    let dates = range.dates(&buckets);
    let empty = Bucket::default();
    let mut series = vec![];
    if range.from.is_some()
        || dates
            .iter()
            .any(|d| buckets.get(d).is_some_and(Bucket::has_data))
    {
        for date in dates {
            series.push(buckets.get(&date).unwrap_or(&empty).present(Some(date)));
        }
    }
    Ok(Json(json!({
        "connection":connection, "interval":range.interval, "from":range.from, "to":range.to,
        "totals":totals.present(None), "series":series
    }))
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_canonical_health_cursors() {
        let date = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        assert_eq!(decode(&encode(date)), Some(date));
        assert_eq!(decode(&(encode(date) + "=")), None);
        for bad in [
            r#"["health-days","2026-02-29"]"#,
            r#"["health-days","0099-02-01"]"#,
            r#"["health-days", "2024-02-29"]"#,
            r#"["friends","2024-02-29"]"#,
        ] {
            assert_eq!(decode(&URL_SAFE_NO_PAD.encode(bad)), None);
        }
    }

    #[test]
    fn sleep_uses_whole_minutes_but_stages_use_seconds() {
        assert_eq!(asleep(90_000, None), Some(120));
        assert_eq!(asleep(90_000, Some(500)), Some(60));
        assert_eq!(asleep(90_000, Some(100_000)), Some(0));
        assert_eq!(seconds(90_500), 91);
        assert_eq!(seconds(-500), 0);
    }

    #[test]
    fn workouts_are_projected_and_sorted_by_instant() {
        let rows = json!([
            {"start":"2026-12-01T09:00:00Z","id":"hidden","strain":"9.126"},
            {"start":"2026-12-01T10:00:00+02:00","sportName":"running"},
            null, {"start":""},
        ]);
        assert_eq!(
            timeline(&rows, true, false).unwrap(),
            vec![
                json!({"startedAt":"2026-12-01T08:00:00.000Z","endedAt":null,"sport":"running","strain":null}),
                json!({"startedAt":"2026-12-01T09:00:00.000Z","endedAt":null,"sport":"workout","strain":9.13}),
            ]
        );
        assert!(timeline(&json!([{"start":"2026-12-01"}]), false, false).is_none());
    }

    #[test]
    fn statistics_skip_missing_values_and_round_hours_first() {
        let mut bucket = Bucket::default();
        assert!(!bucket.has_data());
        bucket.sleep_hours.add(Some(1.234));
        bucket.sleep_hours.add(None);
        bucket.steps.add(Some(11.5));
        let totals = bucket.present(None);
        assert_eq!(totals["averageSleepSeconds"].as_f64(), Some(4428.0));
        assert!(totals.get("averageStepCount").is_none());
        assert!(totals["averageHrvMilliseconds"].is_null());
        assert!(bucket.has_data());
    }
}
