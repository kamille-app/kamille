//! Fitness changes of the app: logging a workout, sending one to Hevy again,
//! and new and changed routines. The drafts are checked by the same code as the
//! website's. The database function also keeps the app's Idempotency-Key, so
//! that a repeat is answered from what the first request did.
use crate::{
    database::PREPARE,
    fitness_receipt::{Receipt, Refused, save},
    parse_uuid, routine_editor, workout_log,
    write_auth::VerifiedWrite,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug)]
pub(crate) enum Change {
    /// A workout in the form of the website, and what only the app sends of it.
    Log {
        workout: Value,
        extras: Value,
    },
    Retry(Uuid),
    CreateRoutine(Value),
    EditRoutine(Uuid, Value),
}
use Change::*;

#[derive(Debug)]
struct Command {
    action: &'static str,
    id: Uuid,
    data: Value,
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

fn command(change: &Change) -> Option<Command> {
    let routine = |data: &Value| routine_editor::draft(data.to_string().as_bytes());
    let (action, id, data) = match change {
        Log { workout, extras } => {
            valid_extras(extras)?;
            new_id(workout["id"].as_str()?)?;
            let (id, draft) = workout_log::draft("create", None, workout.to_string().as_bytes())?;
            if draft["durationSec"].is_null() {
                return None;
            }
            ("log", id, json!({"draft":draft,"extras":extras}))
        }
        Retry(id) => ("retry", *id, json!({})),
        CreateRoutine(data) => {
            let (id, draft) = routine(data)?;
            new_id(&id.to_string())?;
            ("create_routine", id, draft)
        }
        EditRoutine(target, data) => {
            let (id, draft) = routine(data).filter(|(id, _)| id == target)?;
            ("edit_routine", id, draft)
        }
    };
    Some(Command { action, id, data })
}

impl Change {
    /// What a refusal can be, besides the workout or routine not being there.
    fn refuses(&self, code: &str) -> Option<Refused> {
        match (code, self) {
            ("id_taken", Log { .. } | CreateRoutine(_)) => Some(Refused::IdTaken),
            ("hevy_locked", EditRoutine(..)) => Some(Refused::HevyLocked),
            _ => None,
        }
    }

    /// Nothing for an answer that this change cannot have.
    fn read(&self, id: Uuid, value: &Value) -> Option<Result<Receipt, Refused>> {
        let fields = value.as_object()?;
        if let Some(reason) = fields.get("code") {
            let reason = reason.as_str().filter(|_| fields.len() == 1)?;
            return Some(Err(match reason {
                "unexecuted" => Refused::Unexplained,
                "not_found" => Refused::NotFound,
                _ => self.refuses(reason)?,
            }));
        }
        let replayed = value["replayed"].as_bool()?;
        let exported = value["hevyExport"].as_bool()?;
        let status = match self {
            Retry(_) | EditRoutine(..) => 200,
            Log { .. } | CreateRoutine(_) => 201,
        };
        let due = match self {
            Log { .. } => !replayed || !exported,
            Retry(_) => exported != replayed,
            _ => !exported,
        };
        let whole =
            json!({"status":status,"result":{"id":id},"replayed":replayed,"hevyExport":exported});
        (due && *value == whole).then(|| Receipt::read(value).map(Ok))?
    }
}

pub(crate) async fn write(
    pool: &PgPool,
    write: VerifiedWrite,
    change: Change,
    key: Uuid,
    hash: &str,
) -> Result<Receipt, Refused> {
    let cmd = command(&change).ok_or(Refused::Invalid)?;
    let query = sqlx::query_scalar("SELECT public.kamille_api_app_fitness($1,$2,$3,$4,$5,$6,$7)")
        .bind(write.user_id)
        .bind(write.operation_id)
        .bind(cmd.action)
        .bind(cmd.id)
        .bind(cmd.data)
        .bind(key)
        .bind(hash)
        .persistent(*PREPARE);
    save(pool, query, |value| change.read(cmd.id, &value)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "7b99e94a-e9fd-4412-a882-9719e66841ce";
    const OTHER: &str = "cdec5034-6d38-47f6-a4df-23dd9460eabc";

    fn workout(id: &str) -> Value {
        json!({"id":id,"title":"Session","notes":null,"visibility":"followers","sport":"strength",
            "durationSec":25,"startTime":"2026-07-05T00:00:00.000Z","avgHr":null,"distanceM":null,"live":null,
            "exercises":[{"exerciseId":ID,"sets":[{"reps":4,"weightKg":"45.00","durationSec":null,"distanceM":null,"setType":null}]}]})
    }
    fn routine(id: &str) -> Value {
        json!({"id":id,"name":"Session","notes":null,"exercises":[]})
    }
    fn log(workout: Value, extras: Value) -> Option<Command> {
        command(&Log { workout, extras })
    }

    #[test]
    fn new_things_take_only_random_ids() {
        let log = |id: &str| log(workout(id), json!({}));
        let new = |id: &str| command(&CreateRoutine(routine(id)));
        let derived = ID.replace("4412", "5412");
        for make in [&log as &dyn Fn(&str) -> _, &new] {
            assert_eq!(make(ID).unwrap().id.to_string(), ID);
            for bad in [&derived, &ID.to_uppercase(), "", &Uuid::nil().to_string()] {
                assert!(make(bad).is_none());
            }
        }
    }

    #[test]
    fn a_changed_routine_is_the_one_of_the_path() {
        let id = parse_uuid(ID).unwrap();
        let edit = |data: &str| command(&EditRoutine(id, routine(data)));
        assert_eq!(edit(ID).unwrap().id, id);
        assert!(edit(OTHER).is_none());
    }

    #[test]
    fn a_workout_has_a_duration_and_extras_within_their_limits() {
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

    #[test]
    fn only_exact_receipts_and_known_refusals_are_passed_on() {
        let id = parse_uuid(ID).unwrap();
        let log = Log {
            workout: workout(ID),
            extras: json!({}),
        };
        let retry = Retry(id);
        let new = CreateRoutine(routine(ID));
        let edit = EditRoutine(id, routine(ID));
        let done = json!({"status":201,"result":{"id":ID},"replayed":false,"hevyExport":true});
        let receipt = log.read(id, &done).unwrap().unwrap();
        assert_eq!((receipt.status, receipt.id), (201, Some(id)));
        assert!(receipt.export && !receipt.replayed);
        // A repeat must never queue a second export.
        let mut again = done.clone();
        again["replayed"] = json!(true);
        assert!(log.read(id, &again).is_none());
        again["hevyExport"] = json!(false);
        assert!(log.read(id, &again).unwrap().unwrap().replayed);
        for (field, bad) in [
            ("status", json!(200)),
            ("userId", json!("other")),
            ("result", json!({"id":OTHER})),
            ("result", json!({"id":ID,"alreadyFinished":false})),
        ] {
            let mut value = done.clone();
            value[field] = bad;
            assert!(log.read(id, &value).is_none());
        }
        let reset = json!({"status":200,"result":{"id":ID},"replayed":false,"hevyExport":true});
        assert!(retry.read(id, &reset).is_some());
        assert!(edit.read(id, &reset).is_none());
        let mut other = reset;
        other["result"]["id"] = json!(OTHER);
        assert!(retry.read(id, &other).is_none());

        for (change, reason, refused) in [
            (&log, "unexecuted", Some(Refused::Unexplained)),
            (&log, "not_found", Some(Refused::NotFound)),
            (&log, "id_taken", Some(Refused::IdTaken)),
            (&log, "hevy_locked", None),
            (&retry, "id_taken", None),
            (&retry, "routine_not_found", None),
            (&new, "id_taken", Some(Refused::IdTaken)),
            (&new, "hevy_locked", None),
            (&edit, "hevy_locked", Some(Refused::HevyLocked)),
            (&edit, "id_taken", None),
        ] {
            let result = change.read(id, &json!({"code":reason}));
            assert_eq!(result, refused.map(Err), "{reason}");
            assert!(change.read(id, &json!({"code":reason,"id":ID})).is_none());
        }
    }
}
