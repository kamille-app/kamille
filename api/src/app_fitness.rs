//! Fitness changes of the app: the live workout, finished workouts, routines
//! and progress photo uploads. The drafts are checked by the same code as the
//! website's. The database function also keeps the app's Idempotency-Key, so
//! that a repeat is answered from what the first request did, in either service.
use crate::{
    database::PREPARE,
    live_editor,
    live_workout::exercise_id,
    parse_uuid, routine_editor, uploads,
    workout_log::{self, instant},
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// The app's own bodies are at most 256,000 characters. This leaves room for
/// text that takes several bytes, as for the website's editors.
pub(crate) const MAX_BODY: usize = 1_048_576;
pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/fitness/live-workout", post(write))
        .route("/api/v1/fitness/live-workout/{id}", put(write))
        .route("/api/v1/fitness/live-workout/{id}/finish", post(write))
        .route("/api/v1/fitness/workouts", post(write))
        .route("/api/v1/fitness/workouts/{id}", put(write))
        .route("/api/v1/fitness/workouts/{id}/refresh", post(write))
        .route(
            "/api/v1/fitness/workouts/{id}/retry-hevy-export",
            post(write),
        )
        .route("/api/v1/fitness/workouts/{id}/save-as-routine", post(write))
        .route("/api/v1/fitness/routines", post(write))
        .route("/api/v1/fitness/routines/{id}", put(write))
        .route("/api/v1/fitness/photo-uploads", post(write))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Start,
    Save,
    Finish,
    Log,
    Edit,
    Refresh,
    Retry,
    Convert,
    CreateRoutine,
    EditRoutine,
    Upload,
}
use Action::*;

/// The signed method and path. Never percent-decodes the ID.
fn action(method: &Method, path: &str) -> Option<(Action, Option<Uuid>)> {
    let mut parts = path.strip_prefix("/api/v1/fitness/")?.split('/');
    let area = parts.next()?;
    let id = match parts.next() {
        None => None,
        Some(raw) => Some(parse_uuid(raw)?),
    };
    let last = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let post = method == Method::POST;
    let put = method == Method::PUT;
    let action = match (area, id.is_some(), last) {
        ("live-workout", false, None) if post => Start,
        ("live-workout", true, None) if put => Save,
        ("live-workout", true, Some("finish")) if post => Finish,
        ("workouts", false, None) if post => Log,
        ("workouts", true, None) if put => Edit,
        ("workouts", true, Some("refresh")) if post => Refresh,
        ("workouts", true, Some("retry-hevy-export")) if post => Retry,
        ("workouts", true, Some("save-as-routine")) if post => Convert,
        ("routines", false, None) if post => CreateRoutine,
        ("routines", true, None) if put => EditRoutine,
        ("photo-uploads", false, None) if post => Upload,
        _ => return None,
    };
    Some((action, id))
}

/// Only these hold a workout or a routine. The rest keep the usual limit.
pub(crate) fn has_long_body(method: &Method, path: &str) -> bool {
    matches!(
        action(method, path),
        Some((Save | Finish | Log | Edit | CreateRoutine | EditRoutine, _))
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keyed {
    key: String,
    hash: String,
    data: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartData {
    id: String,
    started_at: String,
    routine_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewId {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FinishData {
    workout_id: Option<String>,
    /// Of every exercise in the workout, also without a ticked set.
    exercise_ids: Vec<String>,
    workout: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkoutData {
    workout: Value,
    extras: Value,
}

#[derive(Debug)]
struct Command {
    action: Action,
    id: Uuid,
    data: Value,
    key: Option<Uuid>,
    hash: Option<String>,
}

/// IDs that are worked out from something else are not random ones, and
/// nobody may take one of those.
fn new_id(raw: &str) -> Option<Uuid> {
    exercise_id(raw).filter(|id| id.get_version_num() == 4 && id.to_string() == raw)
}

/// Only what was sent, within the limits of the app's contract.
fn valid_extras(value: &Value) -> Option<()> {
    let fields = value.as_object()?;
    for (name, value) in fields {
        let (min, max) = match name.as_str() {
            "elevationGainM" | "caloriesKcal" => (0, 50_000),
            "maxHr" => (1, 250),
            "rpe" => (1, 10),
            _ => return None,
        };
        if !value.is_null() && !(min..=max).contains(&value.as_u64()?) {
            return None;
        }
    }
    Some(())
}

fn command(method: &Method, uri: &Uri, bytes: &[u8]) -> Option<Command> {
    let (action, path) = action(method, uri.path())?;
    if action == Refresh {
        return (bytes == b"{}").then_some(Command {
            action,
            id: path?,
            data: json!({}),
            key: None,
            hash: None,
        });
    }
    // Serde also takes positional arrays for structs.
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Keyed { key, hash, data } = serde_json::from_slice(bytes).ok()?;
    if !data.is_object()
        || hash.len() != 64
        || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let (id, data) = match action {
        Start => {
            let start: StartData = serde_json::from_value(data).ok()?;
            let routine = match start.routine_id {
                None => None,
                Some(raw) => Some(exercise_id(&raw)?),
            };
            if !instant(&start.started_at) {
                return None;
            }
            (
                new_id(&start.id)?,
                json!({"startedAt":start.started_at,"routineId":routine}),
            )
        }
        Save => {
            live_editor::valid_draft(&data)?;
            (path?, data)
        }
        Finish => {
            let finish: FinishData = serde_json::from_value(data).ok()?;
            // The database puts in the ID that the live workout holds for
            // the finished one. The app never chooses it.
            let (id, draft) =
                workout_log::draft("finish", path, finish.workout.to_string().as_bytes())?;
            if path != Some(id) || finish.exercise_ids.len() > 40 {
                return None;
            }
            let listed = finish
                .exercise_ids
                .iter()
                .map(|raw| {
                    exercise_id(raw)
                        .filter(|id| id.to_string() == *raw)
                        .map(|id| json!({"exerciseId":id}))
                })
                .collect::<Option<Vec<_>>>()?;
            let workout = match finish.workout_id {
                None => None,
                Some(raw) => Some(parse_uuid(&raw)?),
            };
            (
                id,
                json!({"workoutId":workout,"listed":listed,"draft":draft}),
            )
        }
        Log | Edit => {
            let WorkoutData { workout, extras } = serde_json::from_value(data).ok()?;
            valid_extras(&extras)?;
            let bytes = workout.to_string();
            let (id, draft) = if action == Log {
                new_id(workout["id"].as_str()?)?;
                workout_log::draft("create", None, bytes.as_bytes())?
            } else {
                workout_log::draft("update", path, bytes.as_bytes())?
            };
            // An edit that empties the duration needs what is stored.
            if draft["durationSec"].is_null() {
                return None;
            }
            (id, json!({"draft":draft,"extras":extras}))
        }
        Retry => {
            if data != json!({}) {
                return None;
            }
            (path?, data)
        }
        Convert => {
            let NewId { id } = serde_json::from_value(data).ok()?;
            (path?, json!({"routineId":new_id(&id)?}))
        }
        CreateRoutine | EditRoutine => {
            let (id, draft) = routine_editor::draft(data.to_string().as_bytes())?;
            if action == CreateRoutine {
                new_id(&id.to_string())?;
            } else if path != Some(id) {
                return None;
            }
            (id, draft)
        }
        Upload => {
            let (id, data) = uploads::reservation(data.to_string().as_bytes())?;
            (id, data)
        }
        Refresh => return None,
    };
    Some(Command {
        action,
        id,
        data,
        key: Some(parse_uuid(&key)?),
        hash: Some(hash),
    })
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Start => "start",
            Save => "save",
            Finish => "finish",
            Log => "log",
            Edit => "edit",
            Refresh => "refresh",
            Retry => "retry",
            Convert => "convert",
            CreateRoutine => "create_routine",
            EditRoutine => "edit_routine",
            Upload => "upload",
        }
    }
    /// What a refusal can be, besides the workout or routine not being there.
    fn refuses(self, code: &str) -> bool {
        match code {
            "already_in_progress" => self == Start,
            "id_taken" => matches!(self, Start | Log | Convert | CreateRoutine),
            "hevy_locked" => self == EditRoutine,
            "not_strava" => self == Refresh,
            _ => false,
        }
    }
}

fn code(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({"code":code}))).into_response()
}

fn receipt(cmd: &Command, value: Value) -> Option<Response> {
    let fields = value.as_object()?;
    if let Some(reason) = fields.get("code") {
        let reason = reason.as_str().filter(|_| fields.len() == 1)?;
        return match reason {
            "unexecuted" if cmd.key.is_some() => {
                Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response())
            }
            "not_found" => Some(code(StatusCode::NOT_FOUND, reason)),
            "routine_not_found" if matches!(cmd.action, Start | Convert) => {
                Some(code(StatusCode::NOT_FOUND, reason))
            }
            _ if cmd.action.refuses(reason) => Some(code(StatusCode::CONFLICT, reason)),
            _ => None,
        };
    }
    if cmd.action == Refresh {
        return (value == json!({"id":cmd.id})).then(|| Json(value).into_response());
    }
    let replayed = value["replayed"].as_bool()?;
    let exported = value["hevyExport"].as_bool()?;
    let result = &value["result"];
    let id = parse_uuid(result["id"].as_str()?)?;
    let status = match cmd.action {
        Save | Edit | Retry | EditRoutine => 200,
        _ => 201,
    };
    let expected = match cmd.action {
        Save => json!({"id":id,"merged":result["merged"].as_bool()?,
                       "version":result["version"].as_u64().filter(|v| *v > 0)?}),
        Finish => json!({"id":id,"alreadyFinished":result["alreadyFinished"].as_bool()?}),
        _ => json!({"id":id}),
    };
    // Only a repeated upload names another file: the one of the first request.
    let target = match cmd.action {
        Finish => id,
        Convert => parse_uuid(cmd.data["routineId"].as_str()?)?,
        Upload if replayed => id,
        _ => cmd.id,
    };
    let due = match cmd.action {
        Log | Finish => !replayed || !exported,
        Retry => exported != replayed,
        _ => !exported,
    };
    (id == target
        && due
        && value
            == json!({"status":status,"result":expected,"replayed":replayed,"hevyExport":exported}))
    .then(|| Json(value).into_response())
}

fn failure(state: Option<&str>) -> Response {
    match state {
        Some("K0001") => code(StatusCode::CONFLICT, "replay"),
        Some("K0002") => code(StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("22023") => code(StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "app fitness write failed"
            );
            code(StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    }
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_app_fitness($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action.name())
    .bind(cmd.id)
    .bind(&cmd.data)
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => receipt(&cmd, value),
        Err(error) => {
            let state = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(state.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    // A handoff keeps the claim too. Bun must never go on when nobody knows
    // whether this was committed.
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "7b99e94a-e9fd-4412-a882-9719e66841ce";
    const OTHER: &str = "cdec5034-6d38-47f6-a4df-23dd9460eabc";

    fn run(method: Method, path: &str, data: Value) -> Option<Command> {
        let body = json!({"key":OTHER.to_uppercase(),"hash":"a9".repeat(32),"data":data});
        raw(method, path, &body.to_string())
    }
    fn raw(method: Method, path: &str, body: &str) -> Option<Command> {
        let uri = format!("/api/v1/fitness/{path}?id={OTHER}")
            .parse()
            .unwrap();
        command(&method, &uri, body.as_bytes())
    }
    fn workout(id: &str) -> Value {
        json!({"id":id,"title":"Session","notes":null,"visibility":"followers","sport":"strength",
            "durationSec":25,"startTime":"2026-07-05T00:00:00.000Z","avgHr":null,"distanceM":null,"live":null,
            "exercises":[{"exerciseId":ID,"sets":[{"reps":4,"weightKg":"45.00","durationSec":null,"distanceM":null,"setType":null}]}]})
    }
    fn finish() -> Value {
        let mut draft = workout(ID);
        draft["durationSec"] = Value::Null;
        draft["startTime"] = Value::Null;
        draft["live"] = json!({"id":ID,"version":2,"clientId":format!("api-v1:{OTHER}"),
            "now":"2026-07-05T01:00:00.000Z","lastSetAt":null});
        json!({"workoutId":null,"exerciseIds":[ID,OTHER],"workout":draft})
    }

    #[test]
    fn the_signed_method_and_path_choose_the_action_and_target() {
        let id = parse_uuid(ID).unwrap();
        for (method, path, expected) in [
            (Method::POST, "live-workout", Some((Start, None))),
            (
                Method::PUT,
                &*format!("live-workout/{}", ID.to_uppercase()),
                Some((Save, Some(id))),
            ),
            (
                Method::POST,
                &format!("live-workout/{ID}/finish"),
                Some((Finish, Some(id))),
            ),
            (Method::POST, "workouts", Some((Log, None))),
            (
                Method::PUT,
                &format!("workouts/{ID}"),
                Some((Edit, Some(id))),
            ),
            (
                Method::POST,
                &format!("workouts/{ID}/refresh"),
                Some((Refresh, Some(id))),
            ),
            (
                Method::POST,
                &format!("workouts/{ID}/retry-hevy-export"),
                Some((Retry, Some(id))),
            ),
            (
                Method::POST,
                &format!("workouts/{ID}/save-as-routine"),
                Some((Convert, Some(id))),
            ),
            (Method::POST, "routines", Some((CreateRoutine, None))),
            (
                Method::PUT,
                &format!("routines/{ID}"),
                Some((EditRoutine, Some(id))),
            ),
            (Method::POST, "photo-uploads", Some((Upload, None))),
            (Method::PUT, "workouts", None),
            (Method::DELETE, &format!("workouts/{ID}"), None),
            (Method::POST, &format!("workouts/{ID}/finish"), None),
            (Method::POST, &format!("routines/{ID}/refresh"), None),
            (Method::POST, &format!("workouts/{ID}/refresh/x"), None),
            (
                Method::PUT,
                &format!("workouts/{}", ID.replace("7b", "%37b")),
                None,
            ),
        ] {
            assert_eq!(
                action(&method, &format!("/api/v1/fitness/{path}")),
                expected,
                "{method} {path}"
            );
        }
        assert!(has_long_body(&Method::POST, "/api/v1/fitness/workouts"));
        assert!(!has_long_body(
            &Method::POST,
            "/api/v1/fitness/live-workout"
        ));
        assert!(!has_long_body(&Method::DELETE, "/api/v1/fitness/workouts"));
    }

    #[test]
    fn every_keyed_action_needs_a_key_a_hash_and_no_other_owner() {
        let path = format!("workouts/{ID}/retry-hevy-export");
        let hash = "a9".repeat(32);
        assert!(run(Method::POST, &path, json!({})).is_some());
        for bad in [
            json!({}),
            json!({"key":OTHER,"data":{}}),
            json!({"key":OTHER,"hash":"A9".repeat(32),"data":{}}),
            json!({"key":"x","hash":hash,"data":{}}),
            json!({"key":OTHER,"hash":hash,"data":[]}),
            json!({"key":OTHER,"hash":hash,"data":{"userId":"other"}}),
            json!({"key":OTHER,"hash":hash,"data":{},"userId":"other"}),
            json!([OTHER, hash, {}]),
        ] {
            assert!(raw(Method::POST, &path, &bad.to_string()).is_none());
        }
        let refresh = format!("workouts/{ID}/refresh");
        assert!(raw(Method::POST, &refresh, "{}").is_some_and(|c| c.key.is_none()));
        assert!(run(Method::POST, &refresh, json!({})).is_none());
    }

    #[test]
    fn new_things_take_only_random_ids() {
        let start = |id: &str| {
            run(
                Method::POST,
                "live-workout",
                json!({"id":id,"startedAt":"2026-07-05T00:00:00.000Z","routineId":null}),
            )
        };
        let log = |id: &str| {
            run(
                Method::POST,
                "workouts",
                json!({"workout":workout(id),"extras":{}}),
            )
        };
        let convert = |id: &str| {
            run(
                Method::POST,
                &format!("workouts/{ID}/save-as-routine"),
                json!({"id":id}),
            )
        };
        let derived = ID.replace("4412", "5412");
        for make in [&start as &dyn Fn(&str) -> _, &log, &convert] {
            assert!(make(ID).is_some());
            for bad in [&derived, &ID.to_uppercase(), "", &Uuid::nil().to_string()] {
                assert!(make(bad).is_none());
            }
        }
    }

    #[test]
    fn finish_takes_no_id_for_the_workout_and_lists_every_exercise() {
        let path = format!("live-workout/{ID}/finish");
        let cmd = run(Method::POST, &path, finish()).unwrap();
        assert_eq!(cmd.id.to_string(), ID);
        assert_eq!(cmd.data["listed"].as_array().unwrap().len(), 2);
        assert!(cmd.data["draft"].get("id").is_none());
        for change in [
            |d: &mut Value| d["workout"]["id"] = json!(OTHER),
            |d: &mut Value| d["workout"]["live"]["id"] = json!(OTHER),
            |d: &mut Value| d["workout"]["exercises"] = json!([]),
            |d: &mut Value| d["exerciseIds"] = json!(["x"]),
            |d: &mut Value| d["exerciseIds"] = json!(vec![ID; 41]),
            |d: &mut Value| d["workoutId"] = json!("x"),
            |d: &mut Value| d["activityId"] = json!(OTHER),
        ] {
            let mut data = finish();
            change(&mut data);
            assert!(run(Method::POST, &path, data).is_none());
        }
    }

    #[test]
    fn edits_are_bound_to_the_path_and_extras_to_their_limits() {
        let edit = |id: &str, extras: Value| {
            run(
                Method::PUT,
                &format!("workouts/{ID}"),
                json!({"workout":workout(id),"extras":extras}),
            )
        };
        assert!(edit(ID, json!({})).is_some());
        assert!(edit(ID, json!({"rpe":10,"maxHr":null,"caloriesKcal":0})).is_some());
        assert!(edit(OTHER, json!({})).is_none());
        for bad in [
            json!({"rpe":0}),
            json!({"rpe":11}),
            json!({"rpe":1.5}),
            json!({"maxHr":251}),
            json!({"elevationGainM":50_001}),
            json!({"likesCount":1}),
            json!([]),
        ] {
            assert!(edit(ID, bad).is_none());
        }
        let mut open = workout(ID);
        open["durationSec"] = Value::Null;
        assert!(
            run(
                Method::PUT,
                &format!("workouts/{ID}"),
                json!({"workout":open,"extras":{}})
            )
            .is_none()
        );
    }

    #[tokio::test]
    async fn only_exact_receipts_and_known_refusals_are_passed_on() {
        let path = format!("live-workout/{ID}/finish");
        let finish = run(Method::POST, &path, finish()).unwrap();
        let retry = run(
            Method::POST,
            &format!("workouts/{ID}/retry-hevy-export"),
            json!({}),
        )
        .unwrap();
        let refresh = raw(Method::POST, &format!("workouts/{ID}/refresh"), "{}").unwrap();
        let done = json!({"status":201,"result":{"id":OTHER,"alreadyFinished":false},
            "replayed":false,"hevyExport":true});
        assert!(receipt(&finish, done.clone()).is_some());
        // A repeat must never queue a second export.
        let mut again = done.clone();
        again["replayed"] = json!(true);
        assert!(receipt(&finish, again.clone()).is_none());
        again["hevyExport"] = json!(false);
        assert!(receipt(&finish, again).is_some());
        for (field, bad) in [
            ("status", json!(200)),
            ("userId", json!("other")),
            ("result", json!({"id":OTHER})),
        ] {
            let mut value = done.clone();
            value[field] = bad;
            assert!(receipt(&finish, value).is_none());
        }
        let reset = json!({"status":200,"result":{"id":ID},"replayed":false,"hevyExport":true});
        assert!(receipt(&retry, reset.clone()).is_some());
        let mut other = reset;
        other["result"]["id"] = json!(OTHER);
        assert!(receipt(&retry, other).is_none());

        let handoff = json!({"code":"unexecuted"});
        let reply = receipt(&finish, handoff.clone()).unwrap();
        assert_eq!(reply.status(), 204);
        assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
        assert!(receipt(&refresh, handoff).is_none());
        assert!(receipt(&finish, json!({"code":"unexecuted","id":ID})).is_none());
        for (cmd, reason, status) in [
            (&finish, "not_found", Some(404)),
            (&refresh, "not_strava", Some(409)),
            (&finish, "not_strava", None),
            (&retry, "id_taken", None),
            (&retry, "routine_not_found", None),
        ] {
            let reply = receipt(cmd, json!({"code":reason}));
            assert_eq!(reply.map(|r| r.status().as_u16()), status, "{reason}");
        }
        for (state, status) in [
            (Some("K0001"), 409),
            (Some("K0002"), 409),
            (Some("22023"), 400),
            (Some("23505"), 500),
            (None, 500),
        ] {
            assert_eq!(failure(state).status(), status);
        }
    }
}
