//! Create or replace an owned web routine. The gateway normalizes the editor
//! fields; the signed command never supplies exercise names or tracking rules.
use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) const MAX_BODY: usize = 1_048_576;
pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/routines", post(write))
        .route("/api/fitness/workouts/{id}/routine", post(write))
        .route("/api/fitness/routines/{id}", patch(write))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Routine {
    id: String,
    name: String,
    notes: Option<String>,
    exercises: Vec<Exercise>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Exercise {
    exercise_id: String,
    rest_seconds: Option<u32>,
    notes: Option<String>,
    superset_id: Option<u32>,
    sets: Vec<Set>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Set {
    set_type: Option<String>,
    reps: Option<u32>,
    rep_range_start: Option<u32>,
    rep_range_end: Option<u32>,
    weight_kg: Option<String>,
    duration_sec: Option<u32>,
    distance_m: Option<u32>,
}

fn valid_text(s: &str, max: usize) -> bool {
    !s.is_empty() && !s.contains('\0') && js_trim(s) == s && s.encode_utf16().count() <= max
}
pub(crate) fn weight(s: &str) -> bool {
    let Some((whole, frac)) = s.split_once('.') else {
        return false;
    };
    frac.len() == 2
        && frac.bytes().all(|b| b.is_ascii_digit())
        && whole
            .parse::<u32>()
            .is_ok_and(|n| n.to_string() == whole && (n < 1000 || (n == 1000 && frac == "00")))
}
impl Set {
    fn valid(&self) -> bool {
        matches!(
            self.set_type.as_deref(),
            None | Some("warmup" | "dropset" | "failure")
        ) && self.reps.is_none_or(|v| v <= 1000)
            && match (self.rep_range_start, self.rep_range_end) {
                (None, None) => true,
                (Some(a), Some(b)) => a <= b && b <= 1000,
                _ => false,
            }
            && self.weight_kg.as_deref().is_none_or(weight)
            && self.duration_sec.is_none_or(|v| v <= 86400)
            && self.distance_m.is_none_or(|v| v <= 200_000)
    }
}
fn command(method: &Method, uri: &Uri, bytes: &[u8]) -> Option<(&'static str, Uuid, Value)> {
    let (id, draft) = draft(bytes)?;
    let action = match *method {
        Method::POST if uri.path() == "/api/fitness/routines" => "create",
        Method::PATCH
            if uri
                .path()
                .strip_prefix("/api/fitness/routines/")
                .and_then(parse_uuid)
                == Some(id) =>
        {
            "update"
        }
        _ => return None,
    };
    Some((action, id, draft))
}

/// A complete routine and its ID.
pub(crate) fn draft(bytes: &[u8]) -> Option<(Uuid, Value)> {
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let input: Routine = serde_json::from_slice(bytes).ok()?;
    let id = parse_uuid(&input.id)?;
    if id.to_string() != input.id
        || !valid_text(&input.name, 200)
        || !input.notes.as_deref().is_none_or(|n| valid_text(n, 4000))
        || input.exercises.len() > 40
        || input.exercises.iter().map(|e| e.sets.len()).sum::<usize>() > 200
    {
        return None;
    }
    for e in &input.exercises {
        if parse_uuid(&e.exercise_id)?.to_string() != e.exercise_id
            || e.sets.len() > 30
            || !e.sets.iter().all(Set::valid)
            || e.rest_seconds.is_some_and(|v| v > 86400)
            || e.superset_id.is_some_and(|v| v > 999)
            || !e.notes.as_deref().is_none_or(|n| valid_text(n, 4000))
        {
            return None;
        }
    }
    // Reject positional arrays and omitted nullable fields before a replacement
    // could erase saved notes or sets.
    let mut draft = serde_json::to_value(input).ok()?;
    if draft != serde_json::from_slice::<Value>(bytes).ok()? {
        return None;
    }
    draft.as_object_mut()?.remove("id");
    Some((id, draft))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FromWorkout {
    id: String,
}

fn workout_command(uri: &Uri, bytes: &[u8]) -> Option<(Uuid, Uuid)> {
    let workout = parse_uuid(
        uri.path()
            .strip_prefix("/api/fitness/workouts/")?
            .strip_suffix("/routine")?,
    )?;
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let input: FromWorkout = serde_json::from_slice(bytes).ok()?;
    let id = parse_uuid(&input.id)?;
    (id.to_string() == input.id).then_some((workout, id))
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "routine editor failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}
fn receipt(action: &str, id: Uuid, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let status = if value == json!({"code":"not_found"})
        || (action == "workout" && value == json!({"code":"workout_not_found"}))
    {
        StatusCode::NOT_FOUND
    } else if action == "workout" && value == json!({"code":"not_strength"}) {
        StatusCode::BAD_REQUEST
    } else if action == "update" && value == json!({"code":"hevy_locked"}) {
        StatusCode::CONFLICT
    } else if value == json!({"id":id,"replayed":false})
        || (matches!(action, "create" | "workout") && value == json!({"id":id,"replayed":true}))
    {
        StatusCode::OK
    } else {
        return None;
    };
    Some((status, Json(value)).into_response())
}

async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    // The workout route accepts only a new routine ID. All exercise
    // names and metrics come from the owned source in PostgreSQL.
    let (action, id, query) = if method == Method::POST
        && let Some((workout, id)) = workout_command(&uri, &bytes)
    {
        (
            "workout",
            id,
            sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_workout_routine($1,$2,$3,$4)",
            )
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(workout)
            .bind(id),
        )
    } else if let Some((action, id, draft)) = command(&method, &uri, &bytes) {
        (
            action,
            id,
            sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_save_routine($1,$2,$3,$4,$5)",
            )
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(action)
            .bind(id)
            .bind(draft),
        )
    } else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = query.persistent(*PREPARE).fetch_one(&mut *tx).await;
    let reply = match result {
        Ok(value) => receipt(action, id, value),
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
#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "69c6d042-c2b4-402a-b183-8c6ef7628918";
    #[test]
    fn workout_commands_only_accept_a_new_id_and_an_exact_source() {
        let source = format!("/api/fitness/workouts/{}/routine", ID.to_uppercase())
            .parse()
            .unwrap();
        let target = Uuid::nil();
        let body = serde_json::to_vec(&json!({"id":target})).unwrap();
        assert_eq!(
            workout_command(&source, &body),
            Some((parse_uuid(ID).unwrap(), target))
        );
        for invalid in [
            json!({"id":ID,"name":"override"}),
            json!([ID]),
            json!({"id":"bad"}),
            json!({"id":ID.to_uppercase()}),
        ] {
            assert!(workout_command(&source, &serde_json::to_vec(&invalid).unwrap()).is_none());
        }
        let miss = json!({"code":"workout_not_found"});
        assert!(receipt("create", target, miss.clone()).is_none());
        assert_eq!(
            receipt("workout", target, miss).unwrap().status(),
            StatusCode::NOT_FOUND
        );
        assert!(receipt("workout", target, json!({"id":ID,"replayed":false})).is_none());
        assert!(receipt("workout", target, json!({"id":target,"replayed":true})).is_some());
    }
    fn set() -> Value {
        json!({"setType":null,"reps":10,"repRangeStart":null,"repRangeEnd":null,"weightKg":"12.00","durationSec":null,"distanceM":0})
    }
    fn draft() -> Value {
        json!({"id":ID,"name":"A","notes":null,"exercises":[{"exerciseId":ID,"sets":[set()],"notes":null,"supersetId":null,"restSeconds":90}]})
    }
    fn valid(d: Value) -> bool {
        command(
            &Method::POST,
            &"/api/fitness/routines".parse().unwrap(),
            d.to_string().as_bytes(),
        )
        .is_some()
    }
    #[test]
    fn requires_complete_normalized_input() {
        assert!(valid(draft()));
        let mut v = draft();
        v["exercises"][0].as_object_mut().unwrap().remove("notes");
        assert!(!valid(v));
        for (field, value) in [
            ("repRangeEnd", json!(8)),
            ("setType", json!("normal")),
            ("weightKg", json!("1000.01")),
            ("weightKg", json!("1e2")),
            ("weightKg", json!(25)),
            ("reps", json!(-1)),
            ("distanceM", json!(200001)),
        ] {
            let mut v = draft();
            v["exercises"][0]["sets"][0][field] = value;
            assert!(!valid(v));
        }
    }
    #[test]
    fn bounds_full_document() {
        let mut v = draft();
        v["notes"] = json!("😀".repeat(2000));
        assert!(valid(v.clone()));
        v["notes"] = json!("😀".repeat(2001));
        assert!(!valid(v));
        let mut v = draft();
        v["exercises"][0]["sets"] = json!(vec![set(); 30]);
        let exercise = v["exercises"][0].clone();
        v["exercises"] = json!(vec![exercise; 7]);
        assert!(!valid(v));
    }
    #[test]
    fn updates_bind_the_path_and_never_accept_create_receipts() {
        let raw = draft().to_string();
        let update = |id: &str| {
            command(
                &Method::PATCH,
                &format!("/api/fitness/routines/{id}").parse().unwrap(),
                raw.as_bytes(),
            )
        };
        assert!(update(&ID.to_uppercase()).is_some());
        assert!(update(&Uuid::nil().to_string()).is_none());
        let id = parse_uuid(ID).unwrap();
        let replay = json!({"id":id,"replayed":true});
        assert!(receipt("update", id, replay.clone()).is_none());
        assert!(receipt("create", id, replay).is_some());
        assert!(receipt("create", id, json!({"code":"unexecuted","error":true})).is_none());
    }
}
