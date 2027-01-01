use super::*;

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
    let data = normalize(Value::Object(fields), method == Method::POST).ok_or_else(bad)?;
    mutate(write, user, method, uri, data).await
}

pub(super) async fn remove(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
) -> Web {
    mutate(write, user, Method::DELETE, uri, json!({})).await
}

async fn mutate(write: Writer, user: User, method: Method, uri: Uri, data: Value) -> Web {
    let create = method == Method::POST;
    let missing = || ApiError::not_found("Exercise not found");
    if !create && uri.path().rsplit('/').next().and_then(parse_uuid).is_none() {
        return Err(missing());
    }
    match crate::custom_exercise_write::write(
        State(writer(write)?),
        operation(&user),
        method,
        uri,
        json!({"data":data}).to_string().into(),
    )
    .await
    {
        Ok(value) => Ok((
            if create {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            value,
        )
            .into_response()),
        Err((StatusCode::CONFLICT, _)) => Err(ApiError::Web(
            StatusCode::CONFLICT,
            "You already have an exercise with that name",
        )),
        Err((StatusCode::NOT_FOUND | StatusCode::FORBIDDEN, _)) => Err(missing()),
        Err((StatusCode::BAD_REQUEST, _)) => Err(bad()),
        Err((StatusCode::SERVICE_UNAVAILABLE, _)) => {
            Err(ApiError::Busy(Contract::Web, Repeat::Safe))
        }
        Err(_) => Err(ApiError::Web(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save exercise",
        )),
    }
}
