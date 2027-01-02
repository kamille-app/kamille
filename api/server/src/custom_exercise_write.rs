//! The caller normalizes custom exercises. PostgreSQL claims the
//! operation, checks ownership and saves or replays a mobile receipt atomically.
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

use crate::{database::PREPARE, fitness_receipt::Refused, js_trim, write_auth::VerifiedWrite};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Fields {
    name: Option<String>,
    tracking_type: Option<String>,
    equipment: Option<String>,
    primary_muscles: Option<Vec<String>>,
    secondary_muscles: Option<Vec<String>>,
    instructions: Option<String>,
}

pub(crate) enum Action {
    /// The app chooses the ID of a new exercise, the database that of the website.
    Create(Option<Uuid>),
    Update(Uuid),
    Delete(Uuid),
}

pub(crate) struct Command {
    action: &'static str,
    id: Option<Uuid>,
    data: Fields,
    has_equipment: bool,
    has_instructions: bool,
}

fn normalized(value: &str, limit: usize) -> bool {
    !value.contains('\0')
        && js_trim(value) == value
        && (1..=limit).contains(&value.encode_utf16().count())
}

fn valid_fields(data: &Fields) -> bool {
    if data.name.as_deref().is_some_and(|s| !normalized(s, 160))
        || data
            .instructions
            .as_deref()
            .is_some_and(|s| !normalized(s, 4000))
        || !matches!(
            data.tracking_type.as_deref(),
            None | Some(
                "weight_reps"
                    | "reps_only"
                    | "bodyweight_reps"
                    | "bodyweight_assisted_reps"
                    | "duration"
                    | "weight_duration"
                    | "distance_duration"
                    | "short_distance_weight"
            )
        )
        || !matches!(
            data.equipment.as_deref(),
            None | Some(
                "none"
                    | "barbell"
                    | "dumbbell"
                    | "kettlebell"
                    | "machine"
                    | "plate"
                    | "resistance_band"
                    | "suspension"
                    | "cable"
                    | "other"
            )
        )
    {
        return false;
    }
    // The caller deduplicates both lists, keeping shared entries in primary.
    let mut seen = HashSet::new();
    for muscles in [&data.primary_muscles, &data.secondary_muscles]
        .into_iter()
        .flatten()
    {
        if muscles.len() > 8
            || muscles.iter().any(|m| {
                !matches!(
                    m.as_str(),
                    "abdominals"
                        | "shoulders"
                        | "biceps"
                        | "triceps"
                        | "forearms"
                        | "quadriceps"
                        | "hamstrings"
                        | "calves"
                        | "glutes"
                        | "abductors"
                        | "adductors"
                        | "lats"
                        | "upper_back"
                        | "traps"
                        | "lower_back"
                        | "chest"
                        | "cardio"
                        | "neck"
                        | "full_body"
                        | "other"
                ) || !seen.insert(m)
            })
        {
            return false;
        }
    }
    true
}

/// Nothing for fields that cannot be saved. `whole` asks for all of them, as the app
/// sends them, also in an update.
pub(crate) fn command(action: Action, data: Value, whole: bool) -> Option<Command> {
    // Only equipment and instructions can be cleared with null.
    let fields = data.as_object()?;
    if fields
        .iter()
        .any(|(k, v)| v.is_null() && !matches!(k.as_str(), "equipment" | "instructions"))
    {
        return None;
    }
    let empty = fields.is_empty();
    let has_equipment = fields.contains_key("equipment");
    let has_instructions = fields.contains_key("instructions");
    let data: Fields = serde_json::from_value(data).ok()?;
    if !valid_fields(&data) {
        return None;
    }
    let full = data.name.is_some()
        && data.tracking_type.is_some()
        && has_equipment
        && data.primary_muscles.is_some()
        && data.secondary_muscles.is_some()
        && has_instructions;
    let (action, id) = match action {
        Action::Create(id) if full => ("create", id),
        Action::Update(id) if full || !whole => ("update", Some(id)),
        Action::Delete(id) if empty => ("delete", Some(id)),
        _ => return None,
    };
    Some(Command {
        action,
        id,
        data,
        has_equipment,
        has_instructions,
    })
}

/// The exercise, or the receipt of the app's request if there is a `key`.
pub(crate) async fn execute(
    pool: &PgPool,
    write: VerifiedWrite,
    cmd: Command,
    key: Option<(Uuid, &str)>,
) -> Result<Value, Refused> {
    let (key, hash) = key.unzip();
    Ok(sqlx::query_scalar(
        "SELECT public.kamille_api_write_exercise($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(write.user_id)
    .bind(write.operation_id)
    .bind(cmd.action)
    .bind(cmd.id)
    .bind(cmd.data.name)
    .bind(cmd.data.tracking_type)
    .bind(cmd.has_equipment)
    .bind(cmd.data.equipment)
    .bind(cmd.data.primary_muscles)
    .bind(cmd.data.secondary_muscles)
    .bind(cmd.has_instructions)
    .bind(cmd.data.instructions)
    .bind(key)
    .bind(hash)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id() -> Uuid {
        crate::parse_uuid("7B99E94A-E9FD-4412-A882-9719E66841CE").unwrap()
    }

    fn exercise() -> Value {
        json!({
            "name":"Pull-up", "trackingType":"bodyweight_reps", "equipment":null,
            "primaryMuscles":["lats"], "secondaryMuscles":[], "instructions":null
        })
    }

    #[test]
    fn complete_writes_require_both_nullable_fields() {
        let web = |data: &Value| command(Action::Create(None), data.clone(), false);
        let create = |data: &Value| command(Action::Create(Some(id())), data.clone(), true);
        let put = |data: &Value| command(Action::Update(id()), data.clone(), true);
        let mut data = exercise();
        for (cmd, action, target) in [
            (web(&data), "create", None),
            (create(&data), "create", Some(id())),
            (put(&data), "update", Some(id())),
        ] {
            let cmd = cmd.unwrap();
            assert_eq!((cmd.action, cmd.id), (action, target));
            assert!(cmd.has_equipment && cmd.has_instructions);
        }
        for field in data.as_object().unwrap().keys() {
            let mut partial = data.clone();
            partial.as_object_mut().unwrap().remove(field);
            for cmd in [web(&partial), create(&partial), put(&partial)] {
                assert!(cmd.is_none(), "{field}");
            }
        }
        data["id"] = json!(id());
        for cmd in [web(&data), create(&data), put(&data)] {
            assert!(cmd.is_none());
        }
    }

    #[test]
    fn web_patch_preserves_omissions_nulls_and_empty_lists() {
        let patch = |data: Value| command(Action::Update(id()), data, false).unwrap();
        let empty = patch(json!({}));
        assert_eq!(empty.action, "update");
        assert_eq!(empty.id, Some(id()));
        assert!(!empty.has_equipment && !empty.has_instructions);
        let cmd = patch(json!({"equipment":null, "primaryMuscles":[]}));
        assert!(cmd.has_equipment && cmd.data.equipment.is_none());
        assert!(!cmd.has_instructions && cmd.data.instructions.is_none());
        assert_eq!(cmd.data.primary_muscles, Some(vec![]));
        assert!(cmd.data.secondary_muscles.is_none());
        let cmd = patch(json!({"instructions":null, "secondaryMuscles":["biceps","traps"]}));
        assert!(!cmd.has_equipment && cmd.has_instructions);
        assert!(cmd.data.instructions.is_none() && cmd.data.primary_muscles.is_none());
        assert_eq!(cmd.data.secondary_muscles.unwrap(), ["biceps", "traps"]);
        let cmd = patch(json!({"equipment":"barbell", "instructions":"Stand tall."}));
        assert!(cmd.has_equipment && cmd.has_instructions);
        assert_eq!(cmd.data.equipment.as_deref(), Some("barbell"));
        assert_eq!(cmd.data.instructions.as_deref(), Some("Stand tall."));
    }

    #[test]
    fn deletes_have_no_fields() {
        for whole in [true, false] {
            let delete = |data: Value| command(Action::Delete(id()), data, whole);
            let cmd = delete(json!({})).unwrap();
            assert_eq!(cmd.action, "delete");
            assert_eq!(cmd.id, Some(id()));
            assert!(!cmd.has_equipment && !cmd.has_instructions);
            assert!(cmd.data.name.is_none() && cmd.data.tracking_type.is_none());
            assert!(cmd.data.equipment.is_none() && cmd.data.instructions.is_none());
            assert!(cmd.data.primary_muscles.is_none() && cmd.data.secondary_muscles.is_none());
            for data in [
                json!({"equipment":null}),
                json!({"instructions":null}),
                json!({"id":id()}),
                exercise(),
            ] {
                assert!(delete(data).is_none());
            }
        }
    }

    #[test]
    fn rejects_unnormalized_commands() {
        let patch = |data: Value| command(Action::Update(id()), data, false);
        assert!(patch(json!([])).is_none());
        assert!(patch(json!({"name":"💪".repeat(80),"instructions":"💪".repeat(2000)})).is_some());
        for data in [
            json!({"id":id()}),
            json!({"id":null}),
            json!({"userId":"other"}),
            json!({"name":null}),
            json!({"name":"\u{feff}name"}),
            json!({"name":"💪".repeat(81)}),
            json!({"instructions":""}),
            json!({"instructions":"a\0b"}),
            json!({"instructions":"💪".repeat(2001)}),
            json!({"trackingType":"reps"}),
            json!({"equipment":"band"}),
            json!({"primaryMuscles":null}),
            json!({"secondaryMuscles":["quads"]}),
            json!({"primaryMuscles":["lats","lats"]}),
            json!({"primaryMuscles":["lats"],"secondaryMuscles":["lats"]}),
            json!({"primaryMuscles":["chest","neck","lats","cardio","traps","biceps","triceps","calves","glutes"]}),
        ] {
            assert!(patch(data.clone()).is_none(), "{data}");
        }
    }
}
