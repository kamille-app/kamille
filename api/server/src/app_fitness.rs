//! Fitness changes of the app: logging a workout, sending one to Hevy again,
//! and new and changed routines. The drafts are checked by the same code as the
//! website's. The database function also keeps the app's Idempotency-Key, so
//! that a repeat is answered from what the first request did.
use crate::{
    database::{BUSY, PREPARE, state},
    parse_uuid, routine_editor, workout_log,
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Log,
    Retry,
    CreateRoutine,
    EditRoutine,
}
use Action::*;

/// The method and path. Never percent-decodes the ID.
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
        ("workouts", false, None) if post => Log,
        ("workouts", true, Some("retry-hevy-export")) if post => Retry,
        ("routines", false, None) if post => CreateRoutine,
        ("routines", true, None) if put => EditRoutine,
        _ => return None,
    };
    Some((action, id))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keyed {
    key: String,
    hash: String,
    data: Value,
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
    key: Uuid,
    hash: String,
}

/// IDs that are worked out from something else are not random ones, and
/// nobody may take one of those.
fn new_id(raw: &str) -> Option<Uuid> {
    parse_uuid(raw).filter(|id| id.get_version_num() == 4 && id.to_string() == raw)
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
        Log => {
            let WorkoutData { workout, extras } = serde_json::from_value(data).ok()?;
            valid_extras(&extras)?;
            new_id(workout["id"].as_str()?)?;
            let (id, draft) = workout_log::draft("create", None, workout.to_string().as_bytes())?;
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
        CreateRoutine | EditRoutine => {
            let (id, draft) = routine_editor::draft(data.to_string().as_bytes())?;
            if action == CreateRoutine {
                new_id(&id.to_string())?;
            } else if path != Some(id) {
                return None;
            }
            (id, draft)
        }
    };
    Some(Command {
        action,
        id,
        data,
        key: parse_uuid(&key)?,
        hash,
    })
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Log => "log",
            Retry => "retry",
            CreateRoutine => "create_routine",
            EditRoutine => "edit_routine",
        }
    }
    /// What a refusal can be, besides the workout or routine not being there.
    fn refuses(self, code: &str) -> bool {
        match code {
            "id_taken" => matches!(self, Log | CreateRoutine),
            "hevy_locked" => self == EditRoutine,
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
            "unexecuted" => {
                Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response())
            }
            "not_found" => Some(code(StatusCode::NOT_FOUND, reason)),
            _ if cmd.action.refuses(reason) => Some(code(StatusCode::CONFLICT, reason)),
            _ => None,
        };
    }
    let replayed = value["replayed"].as_bool()?;
    let exported = value["hevyExport"].as_bool()?;
    let status = match cmd.action {
        Retry | EditRoutine => 200,
        Log | CreateRoutine => 201,
    };
    let due = match cmd.action {
        Log => !replayed || !exported,
        Retry => exported != replayed,
        _ => !exported,
    };
    (due && value
        == json!({"status":status,"result":{"id":cmd.id},"replayed":replayed,"hevyExport":exported}))
    .then(|| Json(value).into_response())
}

fn failure(state: Option<&str>) -> Response {
    match state {
        Some("K0001") => code(StatusCode::CONFLICT, "replay"),
        Some("K0002") => code(StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("22023") => code(StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => code(StatusCode::SERVICE_UNAVAILABLE, BUSY),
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
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return failure(state(&e).as_deref()),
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
    .bind(&cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => receipt(&cmd, value),
        Err(error) => {
            let state = state(&error);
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
    // "Nothing was changed" is committed too, so that this operation is used up. It is
    // said only after the commit, because before nobody knows how that ends.
    if let Err(e) = tx.commit().await {
        return failure(state(&e).as_deref());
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
    #[test]
    fn the_signed_method_and_path_choose_the_action_and_target() {
        let id = parse_uuid(ID).unwrap();
        for (method, path, expected) in [
            (Method::POST, "workouts", Some((Log, None))),
            (
                Method::POST,
                &*format!("workouts/{ID}/retry-hevy-export"),
                Some((Retry, Some(id))),
            ),
            (Method::POST, "routines", Some((CreateRoutine, None))),
            (
                Method::PUT,
                &format!("routines/{ID}"),
                Some((EditRoutine, Some(id))),
            ),
            (Method::POST, "live-workout", None),
            (Method::POST, "photo-uploads", None),
            (Method::PUT, &format!("workouts/{ID}"), None),
            (Method::PUT, "workouts", None),
            (Method::DELETE, &format!("workouts/{ID}"), None),
            (Method::POST, &format!("workouts/{ID}/finish"), None),
            (Method::POST, &format!("routines/{ID}/refresh"), None),
            (
                Method::POST,
                &format!("workouts/{ID}/retry-hevy-export/x"),
                None,
            ),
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
    }

    #[test]
    fn new_things_take_only_random_ids() {
        let log = |id: &str| {
            run(
                Method::POST,
                "workouts",
                json!({"workout":workout(id),"extras":{}}),
            )
        };
        let routine = |id: &str| {
            run(
                Method::POST,
                "routines",
                json!({"id":id,"name":"Session","notes":null,"exercises":[]}),
            )
        };
        let derived = ID.replace("4412", "5412");
        for make in [&log as &dyn Fn(&str) -> _, &routine] {
            assert!(make(ID).is_some());
            for bad in [&derived, &ID.to_uppercase(), "", &Uuid::nil().to_string()] {
                assert!(make(bad).is_none());
            }
        }
    }

    #[test]
    fn a_workout_has_a_duration_and_extras_within_their_limits() {
        let log = |workout: Value, extras: Value| {
            run(
                Method::POST,
                "workouts",
                json!({"workout":workout,"extras":extras}),
            )
        };
        assert!(log(workout(ID), json!({})).is_some());
        assert!(log(workout(ID), json!({"rpe":10,"maxHr":null,"caloriesKcal":0})).is_some());
        for bad in [
            json!({"rpe":0}),
            json!({"rpe":11}),
            json!({"rpe":1.5}),
            json!({"maxHr":251}),
            json!({"elevationGainM":50_001}),
            json!({"likesCount":1}),
            json!([]),
        ] {
            assert!(log(workout(ID), bad).is_none());
        }
        let mut open = workout(ID);
        open["durationSec"] = Value::Null;
        assert!(log(open, json!({})).is_none());
    }

    #[tokio::test]
    async fn only_exact_receipts_and_known_refusals_are_passed_on() {
        let log = run(
            Method::POST,
            "workouts",
            json!({"workout":workout(ID),"extras":{}}),
        )
        .unwrap();
        let retry = run(
            Method::POST,
            &format!("workouts/{ID}/retry-hevy-export"),
            json!({}),
        )
        .unwrap();
        let done = json!({"status":201,"result":{"id":ID},"replayed":false,"hevyExport":true});
        assert!(receipt(&log, done.clone()).is_some());
        // A repeat must never queue a second export.
        let mut again = done.clone();
        again["replayed"] = json!(true);
        assert!(receipt(&log, again.clone()).is_none());
        again["hevyExport"] = json!(false);
        assert!(receipt(&log, again).is_some());
        for (field, bad) in [
            ("status", json!(200)),
            ("userId", json!("other")),
            ("result", json!({"id":OTHER})),
            ("result", json!({"id":ID,"alreadyFinished":false})),
        ] {
            let mut value = done.clone();
            value[field] = bad;
            assert!(receipt(&log, value).is_none());
        }
        let reset = json!({"status":200,"result":{"id":ID},"replayed":false,"hevyExport":true});
        assert!(receipt(&retry, reset.clone()).is_some());
        let mut other = reset;
        other["result"]["id"] = json!(OTHER);
        assert!(receipt(&retry, other).is_none());

        let reply = receipt(&log, json!({"code":"unexecuted"})).unwrap();
        assert_eq!(reply.status(), 204);
        assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
        assert!(receipt(&log, json!({"code":"unexecuted","id":ID})).is_none());
        for (cmd, reason, status) in [
            (&log, "not_found", Some(404)),
            (&log, "id_taken", Some(409)),
            (&log, "hevy_locked", None),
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
