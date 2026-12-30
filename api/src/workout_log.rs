//! One manual workout writer for after-the-fact logging and live finishes.
//! Only the signed subject can own a log. Names and tracking types come
//! from the locked exercises, and live starts come from the locked draft.
use crate::{live_workout::exercise_id, nutrition::js_trim, routine_editor::weight};
use axum::http::Method;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub(crate) fn action(method: &Method, path: &str) -> Option<(&'static str, Option<Uuid>)> {
    match *method {
        Method::POST if path == "/api/fitness/workouts" => Some(("create", None)),
        Method::PATCH => Some((
            "update",
            Some(exercise_id(path.strip_prefix("/api/fitness/workouts/")?)?),
        )),
        Method::POST => Some((
            "finish",
            Some(exercise_id(
                path.strip_prefix("/api/fitness/live/")?
                    .strip_suffix("/finish")?,
            )?),
        )),
        _ => None,
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Draft {
    id: Uuid,
    title: String,
    notes: Option<String>,
    visibility: String,
    sport: String,
    start_time: Option<String>,
    duration_sec: Option<u32>,
    distance_m: Option<u32>,
    avg_hr: Option<u32>,
    exercises: Vec<Exercise>,
    live: Option<Finish>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Finish {
    id: Uuid,
    version: i32,
    client_id: String,
    now: String,
    last_set_at: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Exercise {
    exercise_id: Uuid,
    sets: Vec<Set>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Set {
    set_type: Option<String>,
    weight_kg: Option<String>,
    reps: Option<u32>,
    distance_m: Option<u32>,
    duration_sec: Option<u32>,
}

pub(crate) fn instant(s: &str) -> bool {
    s.len() == 24
        && !s.starts_with("0000")
        && DateTime::parse_from_rfc3339(s).is_ok_and(|t| {
            t.timestamp_subsec_nanos() < 1_000_000_000
                && t.with_timezone(&Utc)
                    .to_rfc3339_opts(SecondsFormat::Millis, true)
                    == s
        })
}
fn text(s: &str, max: usize) -> bool {
    !s.is_empty() && !s.contains('\0') && s == js_trim(s) && s.encode_utf16().count() <= max
}

/// A complete workout for `action`. `path` is the ID the address names: the
/// workout of an update, or the live workout of a finish.
pub(crate) fn draft(action: &str, path: Option<Uuid>, bytes: &[u8]) -> Option<(Uuid, Value)> {
    let input: Draft = serde_json::from_slice(bytes).ok()?;
    let id = exercise_id(&input.id.to_string())?;
    if !text(&input.title, 200)
        || !input.notes.as_deref().is_none_or(|s| text(s, 4000))
        || !matches!(
            input.visibility.as_str(),
            "public" | "followers" | "private"
        )
        || !matches!(
            input.sport.as_str(),
            "strength" | "run" | "ride" | "walk" | "hike" | "other"
        )
        || input
            .duration_sec
            .is_some_and(|v| !(1..=172800).contains(&v))
        || input.distance_m.is_some_and(|v| v > 500_000)
        || input.avg_hr.is_some_and(|v| !(1..=250).contains(&v))
    {
        return None;
    }
    if let Some(live) = &input.live {
        if action != "finish"
            || Some(live.id) != path
            || live.version < 1
            || live.client_id.contains('\0')
            || !(8..=80).contains(&live.client_id.encode_utf16().count())
            || !instant(&live.now)
            || !live.last_set_at.as_deref().is_none_or(instant)
            || input.sport != "strength"
            || input.start_time.is_some()
            || input.duration_sec.is_some()
        {
            return None;
        }
    } else if action == "finish"
        || (action == "update" && path != Some(id))
        || !instant(input.start_time.as_deref()?)
        || (action == "create" && input.duration_sec.is_none())
    {
        return None;
    }
    if input.sport == "strength" {
        if input.avg_hr.is_some()
            || input.distance_m.is_some()
            || (action != "update" && input.exercises.is_empty())
            || input.exercises.len() > 40
            || input.exercises.iter().map(|e| e.sets.len()).sum::<usize>() > 200
        {
            return None;
        }
        for ex in &input.exercises {
            exercise_id(&ex.exercise_id.to_string())?;
            if !(1..=30).contains(&ex.sets.len()) {
                return None;
            }
            for set in &ex.sets {
                if !matches!(
                    set.set_type.as_deref(),
                    None | Some("warmup" | "dropset" | "failure")
                ) || !set.weight_kg.as_deref().is_none_or(weight)
                    || set.reps.is_some_and(|v| v > 1000)
                    || set.distance_m.is_some_and(|v| v > 200_000)
                    || set.duration_sec.is_some_and(|v| v > 86400)
                {
                    return None;
                }
            }
        }
    } else if !input.exercises.is_empty() {
        return None;
    }
    // Serde can accept positional arrays and omit nullable fields. A complete
    // replacement must instead include every field and canonical UUID.
    let mut draft = serde_json::to_value(input).ok()?;
    if draft != serde_json::from_slice::<Value>(bytes).ok()? {
        return None;
    }
    draft.as_object_mut()?.remove("id");
    Some((id, draft))
}

// The legacy web activity form stores metrics without exercise sets. It has
// a different replay contract from workout logs, including on foreign IDs.
pub(crate) fn manual_command(bytes: &[u8]) -> Option<(Uuid, Value)> {
    let mut data: Value = serde_json::from_slice(bytes).ok()?;
    let object = data.as_object_mut()?;
    let id = crate::parse_uuid(object.remove("id")?.as_str()?)?;
    if object.len() != 13
        || !matches!(
            object.get("sport")?.as_str()?,
            "run" | "walk" | "ride" | "hike" | "strength" | "other"
        )
        || !matches!(
            object.get("visibility")?.as_str()?,
            "public" | "followers" | "private"
        )
    {
        return None;
    }
    for (name, max) in [("title", 200), ("notes", 4000)] {
        let v = object.get(name)?;
        if !v.is_null() && !text(v.as_str()?, max) {
            return None;
        }
    }
    for name in ["startTime", "endTime"] {
        let v = object.get(name)?;
        if !v.is_null() && !instant(v.as_str()?) {
            return None;
        }
    }
    for name in [
        "distanceM",
        "elevationGainM",
        "caloriesKcal",
        "durationSec",
        "avgHr",
        "maxHr",
        "rpe",
    ] {
        let v = object.get(name)?;
        if v.is_null() {
            continue;
        }
        let n = i32::try_from(v.as_u64()?).ok()?;
        if (n == 0 && matches!(name, "durationSec" | "avgHr" | "maxHr" | "rpe"))
            || (name == "rpe" && n > 10)
        {
            return None;
        }
    }
    Some((id, data))
}

#[cfg(test)]
#[test]
fn manual_rejects_spoofed_ownership_and_out_of_range_metrics() {
    use serde_json::json;
    let mut payload = json!({"id":"f8657ea3-8e32-424e-9540-a8d9b054e9cd","sport":"run","visibility":"followers","title":null,"notes":null,"startTime":null,"endTime":null,"distanceM":0,"durationSec":1,"caloriesKcal":null,"elevationGainM":null,"avgHr":null,"maxHr":null,"rpe":10});
    let valid = |v: &Value| manual_command(v.to_string().as_bytes()).is_some();
    assert!(valid(&payload));
    for (k, v) in [
        ("userId", json!("other")),
        ("rpe", json!(11)),
        ("avgHr", json!(0)),
        ("distanceM", json!(0.1)),
        ("notes", json!(" untrimmed")),
        ("startTime", json!("today")),
    ] {
        let mut bad = payload.clone();
        bad[k] = v;
        assert!(!valid(&bad));
    }
    payload.as_object_mut().unwrap().remove("rpe");
    assert!(!valid(&payload));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const ID: &str = "94cb6044-f38c-4871-9688-7c551b70dd6b";
    const LIVE: &str = "cdec5034-6d38-47f6-a4df-23dd9460eabc";
    fn draft() -> Value {
        json!({"id":ID,"title":"Session","notes":null,"visibility":"followers","sport":"strength",
       "durationSec":25,"startTime":"2026-07-05T00:00:00.000Z","avgHr":null,"distanceM":null,"live":null,
       "exercises":[{"exerciseId":ID,"sets":[{"reps":4,"weightKg":"45.00","durationSec":null,"distanceM":null,"setType":null}]}]})
    }
    fn valid(method: Method, path: &str, body: &Value) -> bool {
        action(&method, path).is_some_and(|(action, id)| {
            super::draft(action, id, body.to_string().as_bytes()).is_some()
        })
    }
    #[test]
    fn manual_logs_are_complete_and_path_bound() {
        let create = |v: &Value| valid(Method::POST, "/api/fitness/workouts", v);
        assert!(create(&draft()));
        assert!(valid(
            Method::PATCH,
            &format!("/api/fitness/workouts/{ID}"),
            &draft()
        ));
        assert!(!valid(
            Method::PATCH,
            &format!("/api/fitness/workouts/{LIVE}"),
            &draft()
        ));
        for (key, value) in [
            ("avgHr", json!(70)),
            ("durationSec", json!(0)),
            ("title", json!("  ")),
            ("startTime", json!("today")),
            ("userId", json!(ID)),
        ] {
            let mut d = draft();
            d[key] = value;
            assert!(!create(&d));
        }
        let mut d = draft();
        d["exercises"][0]["sets"][0]["weightKg"] = json!("1000.01");
        assert!(!create(&d));
        let mut d = draft();
        d.as_object_mut().unwrap().remove("notes");
        assert!(!create(&d));
    }
    #[test]
    fn finish_binds_the_live_id_and_never_supplies_stored_timing() {
        let finish =
            |v: &Value| valid(Method::POST, &format!("/api/fitness/live/{LIVE}/finish"), v);
        let mut d = draft();
        d["live"] = json!({"id":LIVE,"version":2,"clientId":"web-client","now":"2026-07-05T01:00:00.000Z","lastSetAt":null});
        assert!(!finish(&d));
        d["durationSec"] = Value::Null;
        d["startTime"] = Value::Null;
        assert!(finish(&d));
        d["live"]["id"] = json!(ID);
        assert!(!finish(&d));
    }
}
