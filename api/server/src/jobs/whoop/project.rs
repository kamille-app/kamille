//! Read overlapping windows so late sleep scores can fill an older day.
//! The cursor moves only once all four collections have been processed.
use chrono::{DateTime, Duration, NaiveDate, SecondsFormat, Utc};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
type Time = DateTime<Utc>;
pub(super) fn iso(t: Time) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}
pub(super) fn instant(v: &Value) -> Option<Time> {
    v.as_str()?.parse().ok()
}
pub(super) fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
pub(super) fn window(cursor: &Value, now: Time, synced: Option<Time>) -> Value {
    let last = now
        .min(synced.unwrap_or(now))
        .min(instant(&cursor["newestAt"]).unwrap_or(now));
    let complete = cursor["backfillComplete"] == true;
    let until = if complete {
        (last - Duration::days(14)).max(now - Duration::days(365))
    } else {
        instant(&cursor["backfillUntil"]).unwrap_or(now - Duration::days(90))
    };
    let end = instant(&cursor["before"]).filter(|_| !complete && now - last <= Duration::days(14));
    let start = until.max(end.unwrap_or(now) - Duration::days(90));
    let done = start == until;
    let mut next = json!({"backfillUntil":iso(until),"backfillComplete":done,"before":(!done).then(||iso(start+Duration::days(2)))});
    if !done || end.is_some() {
        next["newestAt"] = json!(iso(if end.is_some() { last } else { now }));
    }
    json!({"start":iso(start),"end":end.map(iso),"next":next})
}
fn id(v: &Value) -> Option<String> {
    if v.is_number() {
        Some(v.to_string())
    } else {
        text(v).map(str::to_owned)
    }
}
fn whole(v: &Value) -> Option<i32> {
    let n = v.as_f64()?.round();
    (i32::MIN as f64..=i32::MAX as f64)
        .contains(&n)
        .then_some(n as i32)
}
fn offset(s: &str) -> i64 {
    let b = s.as_bytes();
    if b.len() != 6
        || !matches!(b[0], b'+' | b'-')
        || b[3] != b':'
        || !b[1..3].iter().chain(&b[4..]).all(u8::is_ascii_digit)
    {
        return 0;
    }
    let pair = |i: usize| i64::from((b[i] - 48) * 10 + b[i + 1] - 48);
    (pair(1) * 60 + pair(4)) * if b[0] == b'-' { -1 } else { 1 }
}
// A day is the one the person woke up on: where the main sleep ended. Without
// such an end, a cycle that began at 18:00 or later counts for the next day, and
// an earlier one for its own. `save` repeats this for the merged row
// (kamille_whoop_day), as a stored sleep may not be in `row`. A row that only
// adds to a stored cycle has no zone and is left to it.
fn wake_day(row: &Value) -> Option<NaiveDate> {
    let at = instant(&row["sleep_end"])
        .or_else(|| instant(&row["start_time"])?.checked_add_signed(Duration::hours(6)))?;
    let zone = text(&row["timezone_offset"])?;
    at.checked_add_signed(Duration::minutes(offset(zone)))
        .map(|local| local.date_naive())
}
fn cycle(r: &Value) -> Option<Value> {
    let start = instant(&r["start"])?;
    let zone = text(&r["timezone_offset"])?;
    let s = &r["score"];
    Some(
        json!({"external_id":id(&r["id"])?,"start_time":iso(start),"end_time":instant(&r["end"]).map(iso),
 "timezone_offset":zone,"strain_state":text(&r["score_state"])?,"strain":s["strain"].as_f64(),
 "kilojoule":s["kilojoule"].as_f64(),"avg_hr":whole(&s["average_heart_rate"]),"max_hr":whole(&s["max_heart_rate"]),"step_count":whole(&r["step_count"])}),
    )
}
fn sleep(r: &Value) -> Value {
    let s = &r["score"];
    let t = &s["stage_summary"];
    json!({"sleep_external_id":id(&r["id"]),"sleep_state":text(&r["score_state"]),"sleep_start":instant(&r["start"]).map(iso),"sleep_end":instant(&r["end"]).map(iso),
 "performance":s["sleep_performance_percentage"].as_f64(),"consistency":s["sleep_consistency_percentage"].as_f64(),
 "efficiency":s["sleep_efficiency_percentage"].as_f64(),"respiratory_rate":s["respiratory_rate"].as_f64(),
 "in_bed_milli":whole(&t["total_in_bed_time_milli"]),"awake_milli":whole(&t["total_awake_time_milli"]),
 "light_milli":whole(&t["total_light_sleep_time_milli"]),"slow_wave_milli":whole(&t["total_slow_wave_sleep_time_milli"]),
 "rem_milli":whole(&t["total_rem_sleep_time_milli"]),"no_data_milli":whole(&t["total_no_data_time_milli"]),
 "disturbance_count":whole(&t["disturbance_count"]),"sleep_cycle_count":whole(&t["sleep_cycle_count"]),
 "sleep_needed":s["sleep_needed"].as_object()})
}
fn recovery(r: &Value) -> Value {
    let s = &r["score"];
    json!({"recovery_state":text(&r["score_state"]),"recovery_score":whole(&s["recovery_score"]),
 "resting_hr":whole(&s["resting_heart_rate"]),"hrv_rmssd":s["hrv_rmssd_milli"].as_f64(),"spo2":s["spo2_percentage"].as_f64(),
 "skin_temp_c":s["skin_temp_celsius"].as_f64(),"user_calibrating":s["user_calibrating"].as_bool()})
}
fn workout(r: &Value) -> Value {
    let s = &r["score"];
    json!({"id":id(&r["id"]),"sportName":text(&r["sport_name"]).unwrap_or("workout"),"start":r["start"],"end":text(&r["end"]),
 "scoreState":r["score_state"],"strain":s["strain"].as_f64(),"averageHeartRate":whole(&s["average_heart_rate"]),
 "maxHeartRate":whole(&s["max_heart_rate"]),"kilojoule":s["kilojoule"].as_f64(),"distanceMeter":s["distance_meter"].as_f64()})
}
pub(super) fn project(
    [cycles, mut sleeps, mut recoveries, mut workouts]: [Vec<Value>; 4],
    existing: &[Value],
    now: Time,
) -> (Vec<Value>, usize) {
    let total = cycles.len() + sleeps.len() + recoveries.len() + workouts.len();
    let valid = |r: &Value| {
        id(&r["id"]).is_some()
            && instant(&r["start"]).is_some()
            && text(&r["score_state"]).is_some()
    };
    sleeps.retain(|r| valid(r) && id(&r["cycle_id"]).is_some());
    recoveries.retain(|r| {
        id(&r["cycle_id"]).is_some()
            && id(&r["sleep_id"]).is_some()
            && text(&r["score_state"]).is_some()
    });
    workouts.retain(valid);
    let mut days = cycles
        .iter()
        .filter_map(cycle)
        .filter_map(|d| Some((id(&d["external_id"])?, d)))
        .collect::<BTreeMap<_, _>>();
    let skipped = total - days.len() - sleeps.len() - recoveries.len() - workouts.len();
    let mut extra = HashSet::new();
    for d in existing {
        if let Some(key) = id(&d["external_id"])
            && !days.contains_key(&key)
        {
            extra.insert(key.clone());
            days.insert(key, d.clone());
        }
    }
    let mut ranges = days
        .iter()
        .filter_map(|(k, d)| {
            Some((
                extra.contains(k),
                instant(&d["start_time"])?,
                instant(&d["end_time"]).unwrap_or(now),
                k.clone(),
            ))
        })
        .collect::<Vec<_>>();
    ranges.sort_by_key(|(old, start, _, _)| (*old, std::cmp::Reverse(*start)));
    let mut assigned = BTreeMap::<String, Vec<Value>>::new();
    for w in workouts {
        if let Some(at) = instant(&w["start"])
            && let Some((_, _, _, k)) = ranges.iter().find(|(_, a, b, _)| at >= *a && at < *b)
        {
            assigned.entry(k.clone()).or_default().push(workout(&w));
        }
    }
    let mut result = vec![];
    for (key, mut row) in days {
        let related = |r: &&Value| id(&r["cycle_id"]).as_ref() == Some(&key);
        let main = sleeps
            .iter()
            .filter(related)
            .filter(|r| r["nap"] != true)
            .max_by_key(|r| instant(&r["end"]).or_else(|| instant(&r["start"])));
        let main_id = main.and_then(|m| id(&m["id"]));
        let rec = recoveries
            .iter()
            .filter(related)
            .find(|r| main_id.is_none() || id(&r["sleep_id"]) == main_id);
        let naps = sleeps
            .iter()
            .filter(related)
            .filter(|r| r["nap"] == true || id(&r["id"]) != main_id)
            .map(|r| {
                json!({
 "id":id(&r["id"]),"start":r["start"],"end":text(&r["end"]),"scoreState":r["score_state"],
 "performance":r["score"]["sleep_performance_percentage"].as_f64()})
            })
            .collect::<Vec<_>>();
        let activity = assigned.remove(&key).unwrap_or_default();
        if extra.contains(&key) {
            if main.is_none() && rec.is_none() && naps.is_empty() && activity.is_empty() {
                continue;
            }
            row = json!({"external_id":key});
        }
        if let Some(m) = main {
            row.as_object_mut()
                .unwrap()
                .extend(sleep(m).as_object().unwrap().clone());
        }
        if let Some(day) = wake_day(&row) {
            row["local_date"] = json!(day);
        }
        if let Some(r) = rec {
            row.as_object_mut()
                .unwrap()
                .extend(recovery(r).as_object().unwrap().clone());
        }
        row["naps"] = Value::Array(naps);
        row["workouts"] = Value::Array(activity);
        result.push(row);
    }
    (result, skipped)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlap_and_gap() {
        let now = "2026-10-01T12:00:00Z".parse().unwrap();
        let first = window(&Value::Null, now, None);
        assert_eq!(first["start"], "2026-07-03T12:00:00.000Z");
        let gap = window(&first["next"], now, Some(now - Duration::days(200)));
        assert_eq!(gap["next"]["backfillComplete"], false);
        assert_eq!(gap["next"]["before"], "2026-07-05T12:00:00.000Z");
        let more = window(&gap["next"], now + Duration::days(1), Some(now));
        assert_eq!(more["end"], gap["next"]["before"]);
    }
    // The same cases as the database function, in api/parity/whoop-days.sql.
    #[test]
    fn a_day_is_the_one_the_person_woke_up_on() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../../../../parity/whoop-days.json")).unwrap();
        assert!(cases.len() > 35);
        let now = "2026-12-24T00:00:00Z".parse().unwrap();
        let sleeps = |c: &Value| c["sleeps"].as_array().unwrap().clone();
        for c in &cases {
            let (rows, _) = project(
                [vec![c["cycle"].clone()], sleeps(c), vec![], vec![]],
                &[],
                now,
            );
            assert_eq!(rows[0]["local_date"], c["day"], "{}", c["name"]);
        }
        let (rows, skipped) = project(
            [
                cases.iter().map(|c| c["cycle"].clone()).collect(),
                cases.iter().flat_map(sleeps).collect(),
                vec![],
                vec![],
            ],
            &[],
            now,
        );
        assert_eq!(skipped, 0);
        for (row, c) in rows.iter().zip(&cases) {
            assert_eq!(row["local_date"], c["day"], "{}", c["name"]);
        }
    }
    #[test]
    fn a_sleep_that_arrives_alone_leaves_the_day_to_the_database() {
        let start = "2026-12-20T04:35:00.000Z";
        let stored = json!({"external_id":"102","start_time":start,"end_time":null});
        let sleep = json!({"id":"s","cycle_id":102,"score_state":"SCORED","start":start,"end":"2026-12-20T13:10:00Z"});
        let now = "2026-12-20T14:00:00Z".parse().unwrap();
        let (rows, _) = project([vec![], vec![sleep], vec![], vec![]], &[stored], now);
        assert_eq!(rows[0]["sleep_end"], "2026-12-20T13:10:00.000Z");
        assert!(rows[0].get("local_date").is_none());
    }
    #[test]
    fn local_date_and_late_scores() {
        let now = "2026-05-06T12:00:00Z".parse().unwrap();
        let day = json!({"id":1,"start":"2026-05-06T01:00:00Z","timezone_offset":"-04:00","score_state":"PENDING_SCORE"});
        let sleep =
            json!({"id":"s","cycle_id":1,"score_state":"SCORED","start":"2026-05-06T02:00:00Z"});
        let rec = json!({"cycle_id":1,"sleep_id":"s","score_state":"SCORED","score":{"recovery_score":90}});
        let (a, n) = project(
            [vec![day], vec![sleep], vec![rec.clone()], vec![Value::Null]],
            &[],
            now,
        );
        assert_eq!(n, 1);
        // It began at 21:00 and its sleep has no end yet.
        assert_eq!(a[0]["local_date"], "2026-05-06");
        assert_eq!(a[0]["recovery_score"], 90);
        let (b, _) = project([vec![], vec![], vec![rec], vec![]], &a, now);
        assert!(b[0].get("sleep_state").is_none());
        assert_eq!(b[0]["recovery_score"], 90);
    }
}
