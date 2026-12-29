//! Bun normalizes custom exercises before signing. PostgreSQL claims the
//! operation, checks ownership and saves or replays a mobile receipt atomically.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    routing::{delete, patch, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::{Uuid, Version};

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/exercises", post(write))
        .route("/api/fitness/exercises/custom/{id}", patch(write))
        .route("/api/fitness/exercises/custom/{id}", delete(write))
        .route("/api/v1/fitness/exercises", post(write))
        .route("/api/v1/fitness/exercises/{id}", put(write))
        .route("/api/v1/fitness/exercises/{id}", delete(write))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    key: Option<String>,
    hash: Option<String>,
    data: Fields,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Fields {
    id: Option<String>,
    name: Option<String>,
    tracking_type: Option<String>,
    equipment: Option<String>,
    primary_muscles: Option<Vec<String>>,
    secondary_muscles: Option<Vec<String>>,
    instructions: Option<String>,
}

pub(crate) struct Command {
    action: &'static str,
    id: Option<Uuid>,
    data: Fields,
    has_equipment: bool,
    has_instructions: bool,
    key: Option<Uuid>,
    hash: Option<String>,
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
    // The gateway deduplicates both lists, keeping shared entries in primary.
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

pub(crate) fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Read presence separately from the values. Only equipment and instructions
    // can be cleared with null. Decode the original bytes to reject duplicate keys.
    let raw: Value = serde_json::from_slice(body).ok()?;
    let fields = raw.get("data")?.as_object()?;
    if raw.as_object()?.values().any(Value::is_null)
        || fields
            .iter()
            .any(|(k, v)| v.is_null() && !matches!(k.as_str(), "equipment" | "instructions"))
    {
        return None;
    }
    let Envelope { key, hash, data } = serde_json::from_slice(body).ok()?;
    let mobile = uri.path().starts_with("/api/v1/");
    let key = match (mobile, key, &hash) {
        (false, None, None) => None,
        (true, Some(key), Some(hash))
            if hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            Some(parse_uuid(&key)?)
        }
        _ => return None,
    };
    if !valid_fields(&data) {
        return None;
    }
    let has_equipment = fields.contains_key("equipment");
    let has_instructions = fields.contains_key("instructions");
    let full = data.name.is_some()
        && data.tracking_type.is_some()
        && has_equipment
        && data.primary_muscles.is_some()
        && data.secondary_muscles.is_some()
        && has_instructions;
    let (action, id) = match *method {
        Method::POST if full && data.id.is_some() == mobile => {
            let id = if mobile {
                let id = parse_uuid(data.id.as_deref()?)?;
                if id.get_version() != Some(Version::Random) {
                    return None;
                }
                Some(id)
            } else {
                None
            };
            ("create", id)
        }
        Method::PATCH | Method::PUT | Method::DELETE if data.id.is_none() => {
            let id = parse_uuid(uri.path().rsplit('/').next()?)?;
            if !mobile && (id.is_nil() || id.is_max()) {
                return None;
            }
            let action = match *method {
                Method::PATCH if !mobile => "update",
                Method::PUT if mobile && full => "update",
                Method::DELETE if fields.is_empty() => "delete",
                _ => return None,
            };
            (action, Some(id))
        }
        _ => return None,
    };
    Some(Command {
        action,
        id,
        data,
        has_equipment,
        has_instructions,
        key,
        hash,
    })
}

type Failure = (StatusCode, Json<Value>);

fn failure(code: Option<&str>) -> Failure {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("K0008") => (StatusCode::CONFLICT, "name_taken"),
        Some("K0009") => (StatusCode::FORBIDDEN, "forbidden"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "custom exercise write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code": reason})))
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Result<Json<Value>, Failure> {
    let cmd = command(&method, &uri, &body).ok_or_else(|| failure(Some("22023")))?;
    execute(&pool, verified, cmd).await
}

pub(crate) async fn execute(
    pool: &PgPool,
    verified: VerifiedWrite,
    cmd: Command,
) -> Result<Json<Value>, Failure> {
    sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_exercise($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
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
    .bind(cmd.key)
    .bind(cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
    .map(Json)
    .map_err(|err| failure(err.as_database_error().and_then(|e| e.code()).as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "7B99E94A-E9FD-4412-A882-9719E66841CE";
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";

    fn exercise() -> Value {
        json!({
            "name":"Pull-up", "trackingType":"bodyweight_reps", "equipment":null,
            "primaryMuscles":["lats"], "secondaryMuscles":[], "instructions":null
        })
    }

    fn mobile(data: Value) -> Value {
        json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
    }

    fn parse(method: Method, app: bool, body: Value) -> Option<Command> {
        let mut path = if app {
            "/api/v1/fitness/exercises"
        } else {
            "/api/fitness/exercises"
        }
        .to_owned();
        if method != Method::POST {
            if !app {
                path.push_str("/custom");
            }
            path.push_str(&format!("/{ID}?ignored=1"));
        }
        command(&method, &path.parse().unwrap(), body.to_string().as_bytes())
    }

    #[test]
    fn complete_writes_require_both_nullable_fields_and_only_mobile_create_supplies_id() {
        let web = |data: &Value| parse(Method::POST, false, json!({"data":data}));
        let create = |data: &Value| parse(Method::POST, true, mobile(data.clone()));
        let put = |data: &Value| parse(Method::PUT, true, mobile(data.clone()));
        let mut data = exercise();
        let cmd = web(&data).unwrap();
        assert_eq!(cmd.action, "create");
        assert!(cmd.id.is_none() && cmd.key.is_none() && cmd.hash.is_none());
        assert!(cmd.has_equipment && cmd.has_instructions);
        assert!(create(&data).is_none());
        let cmd = put(&data).unwrap();
        assert_eq!(cmd.action, "update");
        assert_eq!(cmd.id, parse_uuid(ID));
        assert!(cmd.has_equipment && cmd.has_instructions);
        for field in data.as_object().unwrap().keys() {
            let mut partial = data.clone();
            partial.as_object_mut().unwrap().remove(field);
            assert!(web(&partial).is_none() && put(&partial).is_none());
            partial["id"] = json!(ID);
            assert!(create(&partial).is_none());
        }
        data["id"] = json!(KEY);
        assert!(create(&data).is_none());
        data["id"] = json!(ID);
        assert!(web(&data).is_none() && put(&data).is_none());
        let cmd = create(&data).unwrap();
        assert_eq!(cmd.id, parse_uuid(ID));
        assert_eq!(cmd.key, parse_uuid(KEY));
        assert_eq!(cmd.hash, Some("a9".repeat(32)));
    }

    #[test]
    fn web_patch_preserves_omissions_nulls_and_empty_lists() {
        let patch = |data: Value| parse(Method::PATCH, false, json!({"data":data})).unwrap();
        let empty = patch(json!({}));
        assert_eq!(empty.action, "update");
        assert_eq!(empty.id, parse_uuid(ID));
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
    fn deletes_require_empty_data_and_the_correct_envelope() {
        for app in [true, false] {
            let body = |data: Value| {
                if app {
                    mobile(data)
                } else {
                    json!({"data":data})
                }
            };
            let cmd = parse(Method::DELETE, app, body(json!({}))).unwrap();
            assert_eq!(cmd.action, "delete");
            assert_eq!(cmd.id, parse_uuid(ID));
            assert!(!cmd.has_equipment && !cmd.has_instructions);
            assert!(cmd.data.name.is_none() && cmd.data.tracking_type.is_none());
            assert!(cmd.data.equipment.is_none() && cmd.data.instructions.is_none());
            assert!(cmd.data.primary_muscles.is_none() && cmd.data.secondary_muscles.is_none());
            assert!(parse(Method::DELETE, !app, body(json!({}))).is_none());
            for data in [
                json!({"equipment":null}),
                json!({"instructions":null}),
                json!({"id":ID}),
                exercise(),
            ] {
                assert!(parse(Method::DELETE, app, body(data)).is_none());
            }
        }
        for (field, invalid) in [
            ("key", "bad".into()),
            ("hash", "A".repeat(64)),
            ("hash", "a".repeat(63)),
        ] {
            let mut body = mobile(json!({}));
            body[field] = json!(invalid);
            assert!(parse(Method::DELETE, true, body).is_none());
        }
    }

    #[test]
    fn rejects_ambiguous_or_unnormalized_commands() {
        let uri = format!("/api/fitness/exercises/custom/{ID}")
            .parse()
            .unwrap();
        for raw in [
            r#"{"data":{"equipment":null,"equipment":"none"}}"#,
            r#"{"data":{},"data":{}}"#,
            r#"{"data":[]}"#,
            r#"{"data":{},"key":null}"#,
            r#"{"userId":"other","data":{}}"#,
        ] {
            assert!(command(&Method::PATCH, &uri, raw.as_bytes()).is_none());
        }
        let patch = |data: Value| parse(Method::PATCH, false, json!({"data":data}));
        assert!(patch(json!({"name":"💪".repeat(80),"instructions":"💪".repeat(2000)})).is_some());
        for data in [
            json!({"id":ID}),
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

    #[test]
    fn only_known_sql_states_have_specific_public_errors() {
        for (state, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0002"), 409, "idempotency_key_reused"),
            (Some("K0003"), 409, "id_taken"),
            (Some("K0004"), 404, "not_found"),
            (Some("K0008"), 409, "name_taken"),
            (Some("K0009"), 403, "forbidden"),
            (Some("22023"), 400, "bad_request"),
            (Some("23505"), 500, "internal_error"),
            (None, 500, "internal_error"),
        ] {
            let (actual, Json(body)) = failure(state);
            assert_eq!(actual.as_u16(), status);
            assert_eq!(body, json!({"code":code}));
        }
    }
}
