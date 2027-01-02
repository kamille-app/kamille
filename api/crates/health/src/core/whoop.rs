//! The WHOOP days. Workouts and naps are stored as WHOOP sent them, so each field of them can be
//! missing or odd.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, NaiveDate, NaiveDateTime};
use kamille_shared::{dates::iso, stats_period::Range, text::js_trim};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A cycle of WHOOP, as the day on which the person woke up.
#[derive(Default)]
pub(crate) struct Day {
    pub local_date: NaiveDate,
    pub start_time: NaiveDateTime,
    pub end_time: Option<NaiveDateTime>,
    pub strain_state: String,
    pub strain: Option<f64>,
    pub kilojoule: Option<f64>,
    pub avg_hr: Option<i32>,
    pub max_hr: Option<i32>,
    pub step_count: Option<i32>,
    pub sleep_state: Option<String>,
    pub sleep_start: Option<NaiveDateTime>,
    pub sleep_end: Option<NaiveDateTime>,
    pub performance: Option<f64>,
    pub consistency: Option<f64>,
    pub efficiency: Option<f64>,
    pub respiratory_rate: Option<f64>,
    pub in_bed_milli: Option<i32>,
    pub awake_milli: Option<i32>,
    pub light_milli: Option<i32>,
    pub slow_wave_milli: Option<i32>,
    pub rem_milli: Option<i32>,
    pub disturbance_count: Option<i32>,
    pub recovery_state: Option<String>,
    pub recovery_score: Option<i32>,
    pub resting_hr: Option<i32>,
    pub hrv_rmssd: Option<f64>,
    pub naps: Value,
    pub workouts: Value,
}

/// What the charts need of a cycle. `asleep_ms` is the sum of the recorded stages of sleep, not
/// the time in bed of the day card. Nothing recorded is no observation.
pub struct Recovery {
    pub local_date: NaiveDate,
    pub recovery_score: Option<i32>,
    pub hrv_rmssd: Option<f64>,
    pub resting_hr: Option<i32>,
    pub strain: Option<f64>,
    pub step_count: Option<i32>,
    pub asleep_ms: Option<i64>,
}

/// The cursor of the list in the app.
pub(crate) fn encode(date: NaiveDate) -> String {
    URL_SAFE_NO_PAD.encode(json!(["health-days", date]).to_string())
}

pub(crate) fn decode(raw: &str) -> Option<NaiveDate> {
    let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [_, value]: [String; 2] = serde_json::from_slice(&bytes).ok()?;
    // A cursor must be canonical. Unlike address dates it has no 1900–2100
    // bound, but years 00–99 fail the reference Date.UTC calendar check.
    let date = value.parse().ok()?;
    (value.len() == 10 && !value.starts_with("00") && encode(date) == raw).then_some(date)
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|v| !v.is_empty())
}

/// A time, or a day without one, which begins at midnight.
fn utc(stamp: &str) -> Option<String> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|t| iso(t.naive_utc()))
        .or_else(|| {
            let date = stamp.parse::<NaiveDate>().ok()?.and_hms_opt(0, 0, 0)?;
            Some(iso(date))
        })
}

/// Whether the app lists this workout: only one that says when it began.
pub(crate) fn listed(workout: &Value) -> bool {
    text(&workout["start"]).is_some_and(|start| utc(start).is_some())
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

fn events(stored: &Value) -> impl Iterator<Item = (&str, &Value)> {
    stored
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| Some((text(&item["start"])?, item)))
}

/// Leave out what does not say when it began. Never forward raw provider JSON.
fn timeline(stored: &Value, workouts: bool) -> Vec<Value> {
    let mut items = vec![];
    for (start, item) in events(stored) {
        let Some(start) = utc(start) else {
            continue;
        };
        let end = text(&item["end"]).and_then(utc);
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
    items
}

impl Day {
    /// As the app shows it, in a list or whole.
    pub(crate) fn present(&self, detail: bool) -> Value {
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
            "napCount":events(&self.naps).count(), "workouts":timeline(&self.workouts, true),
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
            day["naps"] = Value::Array(timeline(&self.naps, false));
        }
        day
    }

    /// What the week on the dashboard and in the app shows of it. It uses whole minutes, also
    /// when only the time in bed was recorded, and the app gets them as seconds.
    pub(crate) fn signal(&self, app: bool) -> Value {
        let minutes = self.in_bed_milli.and_then(|ms| {
            let bed = i64::from(ms);
            let asleep = self
                .awake_milli
                .map_or(bed, |a| (bed - i64::from(a)).max(0));
            (asleep >= -30_000).then_some((asleep + 30_000) / 60_000)
        });
        let kcal = self
            .kilojoule
            .filter(|n| n.is_finite())
            .map(|kj| kj / 4.184)
            .filter(|n| *n >= -0.5)
            .map(|n| n.max(0.0).round() as i64);
        let steps = self.step_count.filter(|n| *n >= 0);
        let performance = self.performance.filter(|n| n.is_finite() && *n >= 0.0);
        let strain = self.strain.filter(|n| n.is_finite());
        if self.recovery_score.is_none()
            && strain.is_none()
            && steps.is_none()
            && performance.is_none()
            && minutes.is_none()
            && kcal.is_none()
        {
            return Value::Null;
        }
        if app {
            json!({"recoveryPercent":self.recovery_score,"strain":strain,"stepCount":steps,
                "sleepPerformancePercent":performance,"sleepSeconds":minutes.map(|n| n*60),"burnedKcal":kcal})
        } else {
            json!({"recoveryScore":self.recovery_score,"strain":strain,"stepCount":steps,
                "sleepPerformance":performance,"timeAsleepMin":minutes,"caloriesBurnedKcal":kcal})
        }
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

/// The statistics of a period in the app.
pub(crate) fn statistics(range: &Range, rows: &[Recovery], connection: Value) -> Value {
    let mut totals = Bucket::default();
    let mut buckets = BTreeMap::<_, Bucket>::new();
    for row in rows {
        totals.add(row);
        buckets
            .entry(range.align(row.local_date))
            .or_default()
            .add(row);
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
    json!({
        "connection":connection, "interval":range.interval, "from":range.from, "to":range.to,
        "totals":totals.present(None), "series":series
    })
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
    fn a_week_shows_whole_minutes_and_nothing_for_an_empty_day() {
        let none = Day::default();
        assert_eq!(none.signal(true), Value::Null);
        assert_eq!(none.signal(false), Value::Null);
        let day = Day {
            strain: Some(f64::NAN),
            step_count: Some(-1),
            performance: Some(-1.0),
            in_bed_milli: Some(90_000),
            awake_milli: Some(500),
            kilojoule: Some(-4.0),
            ..Day::default()
        };
        assert_eq!(
            day.signal(true),
            json!({"recoveryPercent":null,"strain":null,"stepCount":null,
                "sleepPerformancePercent":null,"sleepSeconds":60,"burnedKcal":null})
        );
        assert_eq!(day.signal(false)["timeAsleepMin"], 1);
    }

    #[test]
    fn workouts_are_projected_and_sorted_by_instant() {
        let rows = json!([
            {"start":"2026-12-01T09:00:00Z","id":"hidden","strain":"9.126"},
            {"start":"2026-12-01T10:00:00+02:00","sportName":"running"},
            null, {"start":""}, {"start":"soon"},
        ]);
        assert_eq!(
            timeline(&rows, true),
            vec![
                json!({"startedAt":"2026-12-01T08:00:00.000Z","endedAt":null,"sport":"running","strain":null}),
                json!({"startedAt":"2026-12-01T09:00:00.000Z","endedAt":null,"sport":"workout","strain":9.13}),
            ]
        );
        assert_eq!(
            timeline(&json!([{"start":"2026-12-01","end":"later"}]), false),
            vec![json!({"startedAt":"2026-12-01T00:00:00.000Z","endedAt":null})]
        );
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
