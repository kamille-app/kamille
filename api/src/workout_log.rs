//! One manual workout writer for after-the-fact logging and live finishes.
//! Only the signed subject can own a log. Names and tracking types come
//! from the locked exercises, and live starts come from the locked draft.
use crate::{
    database::PREPARE, live_workout::exercise_id, nutrition::js_trim, routine_editor::weight,
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, post},
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) const MAX_BODY: usize = 131_072;
pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/activities/create", post(manual))
        .route("/api/fitness/workouts", post(write))
        .route("/api/fitness/workouts/{id}", patch(write))
        .route("/api/fitness/live/{id}/finish", post(write))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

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

fn command(method: &Method, uri: &Uri, bytes: &[u8]) -> Option<(&'static str, Uuid, Value)> {
    let (action, path) = action(method, uri.path())?;
    let (id, draft) = draft(action, path, bytes)?;
    Some((action, id, draft))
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

fn receipt(action: &str, id: Uuid, draft: &Value, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let status = if value == json!({"code":"not_found"}) {
        StatusCode::NOT_FOUND
    } else if value == json!({"id":id,"replayed":false,"hevyExport":false})
        || (action != "update"
            && (value == json!({"id":id,"replayed":true,"hevyExport":false})
                || (draft["sport"] != "other"
                    && value == json!({"id":id,"replayed":false,"hevyExport":true}))))
    {
        StatusCode::OK
    } else {
        return None;
    };
    Some((status, Json(value)).into_response())
}
fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "workout log failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}
async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    let Some((action, id, draft)) = command(&method, &uri, &bytes) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_workout_log($1,$2,$3,$4,$5)")
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(action)
            .bind(id)
            .bind(&draft)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) => receipt(action, id, &draft, value),
        Err(e) => {
            let code = e.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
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

async fn manual(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    bytes: Bytes,
) -> Response {
    let Some((id, data)) = manual_command(&bytes) else {
        return failure(Some("22023"));
    };
    let answer =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_manual_activity($1,$2,$3,$4)")
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(id)
            .bind(data)
            .persistent(*PREPARE)
            .fetch_one(&pool)
            .await;
    match answer {
        Ok(value) if value == json!({"code":"unexecuted"}) => {
            (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
        }
        Ok(value)
            if value["createdAt"].as_str().is_some_and(instant)
                && value == json!({"id":id,"createdAt":value["createdAt"]}) =>
        {
            Json(value).into_response()
        }
        Ok(_) => failure(None),
        Err(e) => failure(e.as_database_error().and_then(|e| e.code()).as_deref()),
    }
}

#[cfg(test)]
#[test]
fn manual_rejects_spoofed_ownership_and_out_of_range_metrics() {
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
    const ID: &str = "94cb6044-f38c-4871-9688-7c551b70dd6b";
    const LIVE: &str = "cdec5034-6d38-47f6-a4df-23dd9460eabc";
    fn draft() -> Value {
        json!({"id":ID,"title":"Session","notes":null,"visibility":"followers","sport":"strength",
       "durationSec":25,"startTime":"2026-07-05T00:00:00.000Z","avgHr":null,"distanceM":null,"live":null,
       "exercises":[{"exerciseId":ID,"sets":[{"reps":4,"weightKg":"45.00","durationSec":null,"distanceM":null,"setType":null}]}]})
    }
    fn valid(method: Method, path: &str, body: &Value) -> bool {
        command(&method, &path.parse().unwrap(), body.to_string().as_bytes()).is_some()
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
    #[test]
    fn rejects_impossible_exports_and_edit_replays() {
        let id = exercise_id(ID).unwrap();
        let replay = json!({"id":id,"replayed":true,"hevyExport":false});
        assert!(receipt("update", id, &draft(), replay.clone()).is_none());
        assert!(receipt("finish", id, &draft(), replay).is_some());
        assert!(
            receipt(
                "create",
                id,
                &draft(),
                json!({"id":id,"replayed":true,"hevyExport":true})
            )
            .is_none()
        );
    }
}
