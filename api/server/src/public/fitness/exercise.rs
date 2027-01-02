use super::*;
use crate::{
    custom_exercise_write::{Action, command, execute},
    fitness_receipt::Refused,
};

fn normalize(input: Value, create: bool) -> Option<Value> {
    let mut data = json!({});
    for key in [
        "name",
        "trackingType",
        "equipment",
        "instructions",
        "primaryMuscles",
        "secondaryMuscles",
    ] {
        if !create && input.get(key).is_none() {
            continue;
        }
        data[key] = match key {
            "name" => json!(text(&input[key], 160)?),
            "trackingType" => input[key].clone(),
            "equipment" if input[key] == "" => Value::Null,
            "equipment" => input[key].clone(),
            "instructions" => json!(match input.get(key) {
                Some(v) => Some(text(v, 4000)?).filter(|s| !s.is_empty()),
                None => None,
            }),
            _ => {
                let mut accepted = Vec::new();
                for m in array(input.get(key), 8)? {
                    let muscle = m.as_str()?;
                    if !accepted.contains(&muscle)
                        && !data["primaryMuscles"]
                            .as_array()
                            .is_some_and(|a| a.contains(m))
                    {
                        accepted.push(muscle);
                    }
                }
                json!(accepted)
            }
        };
    }
    Some(data)
}

pub(super) async fn save(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    method: Method,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let create = method == Method::POST;
    let data = normalize(Value::Object(fields), create).ok_or_else(bad)?;
    let action = if create {
        Action::Create(None)
    } else {
        Action::Update(target(&uri)?)
    };
    mutate(write, user, action, data).await
}

pub(super) async fn remove(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
) -> Web {
    mutate(write, user, Action::Delete(target(&uri)?), json!({})).await
}

fn missing() -> ApiError {
    ApiError::not_found("Exercise not found")
}

/// As it was sent. An escaped ID is none.
fn target(uri: &Uri) -> Result<Uuid, ApiError> {
    let id = uri.path().rsplit('/').next().and_then(parse_uuid);
    id.ok_or_else(missing)
}

async fn mutate(write: Writer, user: User, action: Action, data: Value) -> Web {
    let status = if matches!(action, Action::Create(_)) {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let pool = writer(write)?;
    if matches!(action, Action::Update(id) | Action::Delete(id) if id.is_nil() || id.is_max()) {
        return Err(bad());
    }
    let cmd = command(action, data, false).ok_or_else(bad)?;
    let Extension(operation) = operation(&user);
    match execute(&pool, operation, cmd, None).await {
        Ok(value) => Ok((status, Json(value)).into_response()),
        Err(Refused::NameTaken | Refused::IdTaken | Refused::KeyReused | Refused::Repeated) => {
            Err(ApiError::Web(
                StatusCode::CONFLICT,
                "You already have an exercise with that name",
            ))
        }
        Err(Refused::NotFound | Refused::ReadOnly) => Err(missing()),
        Err(Refused::Invalid) => Err(bad()),
        Err(Refused::Busy) => Err(ApiError::Busy(Contract::Web, Repeat::Safe)),
        Err(Refused::Unexplained | Refused::HevyLocked | Refused::Failed) => Err(ApiError::Web(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save exercise",
        )),
    }
}
