use super::*;
use chrono::NaiveDate;

pub(in crate::public) fn canonical(v: &Value) -> Option<Value> {
    let name = text(&v["name"], 40).filter(|s| !s.is_empty())?;
    let kind = v["kind"].as_str()?;
    let unit = text(&v["unit"], 16).filter(|s| !s.is_empty())?;
    let n = v["value"].as_f64().filter(|n| *n > 0.)?;
    let (unit, value) = match (kind, unit) {
        ("weight", "kg") | ("length", "cm") | ("custom", _) => (unit, n),
        ("weight", "lbs") => ("kg", n / 2.20462),
        ("length", "in") => ("cm", n * 2.54),
        _ => return None,
    };
    let value = decimal(value).filter(|v| v != "0.00")?;
    Some(json!({"name":name,"value":value,"kind":kind,"unit":unit}))
}

pub(super) async fn create(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let raw = fields
        .get("recordedAt")
        .and_then(Value::as_str)
        .ok_or_else(bad)?;
    let date = raw
        .parse::<NaiveDate>()
        .ok()
        .filter(|d| raw.len() == 10 && raw == d.to_string() && raw >= "0001-01-01")
        .ok_or_else(bad)?;
    let notes = fields
        .get("notes")
        .map(|v| text(v, 2000).ok_or_else(bad))
        .transpose()?
        .filter(|s| !s.is_empty());
    let measures = array(fields.get("measurements"), 20)
        .ok_or_else(bad)?
        .iter()
        .map(canonical)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(bad)?;
    let mut files = Vec::new();
    for value in array(fields.get("fileIds"), 6).ok_or_else(bad)? {
        let id = value.as_str().and_then(parse_uuid).ok_or_else(bad)?;
        if files.contains(&id) {
            return Ok(invalid(
                false,
                "fileIds",
                "Duplicate photos are not allowed",
            ));
        }
        files.push(id);
    }
    if files.is_empty() && measures.is_empty() {
        return Ok(invalid(false, "", "Add a photo or a measurement"));
    }
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_fitness_progress($1,$2,NULL,$3,$4,$5,$6)",
    )
    .bind(user.id)
    .bind(Uuid::new_v4())
    .bind(date)
    .bind(notes)
    .bind(json!(measures))
    .bind(files)
    .persistent(*PREPARE)
    .fetch_one(&writer(write)?)
    .await
    .map_err(failed)?;
    match result["code"].as_str() {
        Some("unavailable") => Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "One or more photos are unavailable",
        )),
        Some("used") => Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "One or more photos are already used",
        )),
        _ => Ok((StatusCode::CREATED, Json(result)).into_response()),
    }
}

pub(super) async fn remove(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Web {
    let missing = || ApiError::not_found("Progress entry not found");
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_fitness_progress($1,$2,$3,NULL,NULL,NULL,NULL)",
    )
    .bind(user.id)
    .bind(Uuid::new_v4())
    .bind(id)
    .persistent(*PREPARE)
    .fetch_one(&writer(write)?)
    .await
    .map_err(failed)?;
    if result["deleted"] != true {
        return Err(missing());
    }
    Ok(Json(json!({"success":true})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measurements() {
        assert_eq!(
            canonical(&json!({"name":" A ","value":100,"kind":"weight","unit":"lbs"})).unwrap()["value"],
            "45.36"
        );
        assert_eq!(
            canonical(&json!({"name":" A ","value":1.125,"kind":"custom","unit":"kg"})).unwrap()["value"],
            "1.13"
        );
        assert!(canonical(&json!({"name":" A ","value":12,"kind":"length","unit":"kg"})).is_none());
    }
}
