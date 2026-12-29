use super::*;
use sqlx::PgConnection;

fn missing() -> ApiError {
    ApiError::not_found("Routine not found")
}
fn locked() -> ApiError {
    ApiError::Web(
        StatusCode::CONFLICT,
        "Hevy routines stay in sync. Duplicate this one to edit it.",
    )
}

pub(super) fn notes(v: &Value) -> Option<Option<&str>> {
    if v.is_null() {
        Some(None)
    } else {
        Some(Some(text(v, 4000)?).filter(|s| !s.is_empty()))
    }
}
pub(super) fn integer(v: &Value, strings: bool) -> Option<Value> {
    if v.is_null() || v == "" {
        return Some(Value::Null);
    }
    let n = if strings && v.is_string() {
        js_trim(v.as_str()?).parse::<f64>().ok()?
    } else {
        v.as_f64()?
    };
    (n.fract() == 0. && (0.0..=500000.).contains(&n)).then(|| json!(n as u32))
}
fn weight(v: &Value) -> Option<Value> {
    if v.is_null() || v == "" {
        return Some(Value::Null);
    }
    let kg = if let Some(text) = v.as_str() {
        let s = js_trim(text);
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if !s
            .split_once('.')
            .map_or_else(|| digits(s), |(a, b)| digits(a) && digits(b))
        {
            return None;
        }
        s.parse::<f64>().ok()?
    } else {
        v.as_f64()?
    };
    (kg <= 1000.).then_some(json!(decimal(kg)?))
}
pub(super) fn set(v: &Value, planned: bool) -> Option<Value> {
    v.as_object()?;
    let mut out = json!({"setType":if v["setType"]=="normal"||v["setType"]==""{Value::Null}else{v["setType"].clone()},
  "weightKg":weight(&v["weightKg"])?,
  "reps":integer(&v["reps"],planned)?,"distanceM":integer(&v["distanceM"],planned)?,
  "durationSec":integer(&v["durationSec"],planned)?});
    if planned {
        for name in ["repRangeStart", "repRangeEnd"] {
            out[name] = integer(&v[name], true)?;
        }
    }
    Some(out)
}
pub(super) fn exercises(v: &Value, planned: bool) -> Option<Vec<Value>> {
    if v.is_null() {
        return Some(vec![]);
    }
    v.as_array()?
        .iter()
        .map(|exercise| {
            let id = parse_uuid(exercise["exerciseId"].as_str()?)?;
            let sets = array(exercise.get("sets").filter(|v| !v.is_null()), 30)?
                .iter()
                .map(|s| set(s, planned))
                .collect::<Option<Vec<_>>>()?;
            let mut item = json!({"exerciseId":id,"sets":sets});
            if planned {
                item["restSeconds"] = integer(&exercise["restSeconds"], true)?;
                item["supersetId"] = integer(&exercise["supersetId"], true)?;
                item["notes"] = json!(notes(&exercise["notes"])?);
            }
            Some(item)
        })
        .collect()
}

pub(super) async fn save(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    method: Method,
    Input { fields, .. }: Input<false>,
) -> Web {
    let v = Value::Object(fields);
    let update = method == Method::PATCH;
    let raw = if update {
        uri.path().rsplit('/').next().ok_or_else(missing)?
    } else {
        v["id"].as_str().ok_or_else(bad)?
    };
    let id = parse_uuid(raw).ok_or_else(if update { missing } else { bad })?;
    let body = json!({"id":id,"name":text(&v["name"],200).ok_or_else(bad)?,"notes":notes(&v["notes"]).ok_or_else(bad)?,"exercises":exercises(&v["exercises"],true).ok_or_else(bad)?});
    let (_, draft) = crate::routine_editor::draft(body.to_string().as_bytes()).ok_or_else(bad)?;
    let mut result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_save_routine($1,$2,$3,$4,$5)")
            .bind(user.id)
            .bind(Uuid::new_v4())
            .bind(if update { "update" } else { "create" })
            .bind(id)
            .bind(draft)
            .persistent(*PREPARE)
            .fetch_one(&writer(write)?)
            .await
            .map_err(failed)?;
    match result["code"].as_str() {
        Some("not_found") => Err(missing()),
        Some("hevy_locked") => Err(locked()),
        Some(_) => Ok(field_error("exercises", "Choose an available exercise.")),
        None => {
            if update {
                result["id"] = json!(raw);
            }
            Ok(saved(update, result))
        }
    }
}

pub(super) async fn copy_into(
    db: &mut PgConnection,
    user: &str,
    action: &str,
    source: Uuid,
    id: Uuid,
) -> Result<Value, ApiError> {
    sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_fitness_copy($1,$2,$3,$4,$5)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(action)
        .bind(source)
        .bind(id)
        .persistent(*PREPARE)
        .fetch_one(db)
        .await
        .map_err(failed)
}

pub(super) async fn copy(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Path(raw): Path<String>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let workout = uri.path().ends_with("/routine");
    let source = parse_uuid(&raw).ok_or_else(if workout { missing_workout } else { missing })?;
    let id = fields
        .get("id")
        .and_then(Value::as_str)
        .and_then(parse_uuid)
        .ok_or_else(bad)?;
    let mut db = writer(write)?.acquire().await.map_err(failed)?;
    let result = copy_into(
        &mut db,
        &user.id,
        if workout { "convert" } else { "duplicate" },
        source,
        id,
    )
    .await?;
    match result["code"].as_str() {
        Some("not_found") => Err(missing()),
        Some("workout_not_found") => Err(missing_workout()),
        Some("not_strength") => Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Only a strength workout can be saved as a routine.",
        )),
        Some(_) => Ok(field_error(
            "exercises",
            "Use at most 40 exercises and 30 sets on each.",
        )),
        None => Ok(saved(false, result)),
    }
}

pub(super) async fn remove(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Web {
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_routine($1,$2,'delete',$3,NULL,NULL,NULL)",
    )
    .bind(user.id)
    .bind(Uuid::new_v4())
    .bind(id)
    .persistent(*PREPARE)
    .fetch_one(&writer(write)?)
    .await
    .map_err(workout_db)?;
    if result["id"] != json!(id) {
        return Err(locked());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}
