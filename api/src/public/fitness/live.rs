use super::*;
use crate::live_workout::{SavedView, exercise_id, saved_view, web_document};
use chrono::{DateTime, Utc};
use sqlx::PgConnection;

fn live_view(mut receipt: Value) -> Result<Value, ApiError> {
    if receipt["code"] == "not_found" {
        return Err(missing_workout());
    }
    if receipt["code"] == "routine_not_found" {
        return Err(ApiError::not_found("Routine not found"));
    }
    match saved_view(receipt["workout"].take(), receipt["history"].take()) {
        Some(SavedView::Ready(v)) => Ok(v),
        _ => Err(ApiError::Web(
            StatusCode::CONFLICT,
            "Could not load this workout",
        )),
    }
}

async fn editor(
    db: &mut PgConnection,
    user: &str,
    action: &str,
    id: Option<Uuid>,
    data: Option<&Value>,
) -> Result<Value, ApiError> {
    sqlx::query_scalar("SELECT public.kamille_api_live_editor($1,$2,$3,$4,$5)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(action)
        .bind(id)
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(db)
        .await
        .map_err(workout_db)
}

pub(super) async fn start(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let missing = || ApiError::not_found("Routine not found");
    let routine = fields
        .get("routineId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| exercise_id(s).ok_or_else(missing))
        .transpose()?;
    let mut tx = writer(write)?.begin().await.map_err(failed)?;
    let mut result = editor(&mut tx, &user.id, "start", routine, None).await?;
    let existing = if let Some(id) = routine
        && result["code"] == "unexecuted"
    {
        // An imported routine can reference a missing or removed exercise.
        let copy = routines::copy_into(&mut tx, &user.id, "start", id, Uuid::new_v4()).await?;
        if copy["code"] == "not_found" {
            return Err(missing());
        }
        let existing = copy["existing"].as_bool().ok_or_else(bad)?;
        result = editor(&mut tx, &user.id, "start", None, None).await?;
        existing
    } else {
        result["kind"] == "existing"
    };
    let view = live_view(result)?;
    tx.commit().await.map_err(failed)?;
    Ok((
        if existing {
            StatusCode::CONFLICT
        } else {
            StatusCode::CREATED
        },
        Json(json!({"alreadyRunning":existing,"workout":view})),
    )
        .into_response())
}

fn next_key(key: &str) -> String {
    if key.len() == 36
        && let Ok(id) = Uuid::parse_str(key)
    {
        let mask = (1u128 << 48) - 1;
        let n = id.as_u128();
        return Uuid::from_u128((n & !mask) | (n.wrapping_add(1) & mask)).to_string();
    }
    format!("{key}~")
}

pub(in crate::public) fn related(a: &Value, b: &Value) -> bool {
    if a["key"] == b["key"] {
        return true;
    }
    if a["exerciseId"] != b["exerciseId"] {
        return false;
    }
    let mut left = a["key"].as_str().unwrap_or_default().to_owned();
    let mut right = b["key"].as_str().unwrap_or_default().to_owned();
    for _ in 1..10 {
        left = next_key(&left);
        right = next_key(&right);
        if left == b["key"] || right == a["key"] {
            return true;
        }
    }
    false
}

fn split_long(groups: &mut Vec<Value>) -> Option<()> {
    while let Some(index) = groups
        .iter()
        .position(|g| g["sets"].as_array().is_some_and(|s| s.len() > 30))
    {
        let key = next_key(groups[index]["key"].as_str()?);
        if key.encode_utf16().count() > 80 {
            return None;
        }
        let extra = groups[index]["sets"].as_array_mut()?.split_off(30);
        if let Some(next) = groups.iter().position(|g| g["key"] == key) {
            if groups[next]["exerciseId"] != groups[index]["exerciseId"] {
                return None;
            }
            groups[next]["sets"].as_array_mut()?.extend(extra);
        } else {
            if groups.len() >= 40 {
                return None;
            }
            let mut new = groups[index].clone();
            new["key"] = json!(key);
            new["sets"] = Value::Array(extra);
            groups.insert(index + 1, new);
        }
    }
    Some(())
}

// Preserve server ordering and metadata, and take a local tick only when
// the stored set is not already completed. A removed unticked set stays gone.
pub(in crate::public) fn merge(mut newer: Value, local: &Value) -> Option<Value> {
    let groups = newer["exercises"].as_array_mut()?;
    for exercise in local["exercises"].as_array()? {
        let own = groups.iter().position(|g| g["key"] == exercise["key"]);
        if let Some(i) = own
            && groups[i]["restSeconds"].is_null()
        {
            groups[i]["restSeconds"] = exercise["restSeconds"].clone();
        }
        let target = own.or_else(|| groups.iter().position(|g| related(g, exercise)));
        let mut missing = Vec::new();
        for tick in exercise["sets"]
            .as_array()?
            .iter()
            .filter(|s| s["completed"] == true)
        {
            let existing = groups
                .iter_mut()
                .filter(|g| target.is_none() || related(g, exercise))
                .flat_map(|g| g["sets"].as_array_mut().into_iter().flatten())
                .find(|s| s["key"] == tick["key"]);
            if let Some(stored) = existing {
                if target.is_some() && stored["completed"] != true {
                    for key in [
                        "setType",
                        "weightKg",
                        "reps",
                        "durationSec",
                        "distanceM",
                        "completed",
                        "completedAt",
                    ] {
                        stored[key] = tick[key].clone();
                    }
                }
            } else {
                missing.push(tick.clone())
            }
        }
        if !missing.is_empty() {
            if let Some(i) = target {
                groups[i]["sets"].as_array_mut()?.extend(missing);
            } else {
                let mut appended = exercise.clone();
                appended["sets"] = Value::Array(missing);
                groups.push(appended);
            }
        }
    }
    split_long(groups)?;
    if newer["defaultRestSec"].is_null() {
        newer["defaultRestSec"] = local["defaultRestSec"].clone()
    }
    if !newer["rest"].is_null() && newer["rest"]["endsAt"] == local["rest"]["endsAt"] {
        for key in ["exerciseKey", "startedAt"] {
            if newer["rest"][key].is_null() {
                newer["rest"][key] = local["rest"][key].clone()
            }
        }
    }
    web_document(newer)
}

pub(in crate::public) fn completed(doc: &Value) -> Option<(Vec<Value>, Option<&str>)> {
    let mut tick: Option<&str> = None;
    let mut groups = Vec::new();
    for group in doc["exercises"].as_array()? {
        let mut sets = Vec::new();
        for set in group["sets"]
            .as_array()?
            .iter()
            .filter(|s| s["completed"] == true)
        {
            tick = tick.max(set["completedAt"].as_str());
            let mut item = set.clone();
            let mut filled = false;
            for k in ["weightKg", "reps", "durationSec", "distanceM"] {
                if item[k].is_null() {
                    item[k] = set["plan"][k].clone()
                }
                filled |= !item[k].is_null();
            }
            if filled {
                sets.push(routines::set(&item, false)?);
            }
        }
        if !sets.is_empty() {
            groups.push(
                json!({"exerciseId":exercise_id(group["exerciseId"].as_str()?)?,"sets":sets}),
            );
        }
    }
    Some((groups, tick))
}

pub(super) async fn save(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    method: Method,
    Input { fields, .. }: Input<false>,
) -> Web {
    let id = exercise_id(&raw).ok_or_else(missing_workout)?;
    let finishing = method == Method::POST;
    let v = Value::Object(fields);
    if v.to_string().len() > 256_000 {
        return Err(ApiError::Web(
            StatusCode::PAYLOAD_TOO_LARGE,
            "This workout is too large.",
        ));
    }
    let title = text(&v["title"], 200)
        .filter(|s| !s.is_empty())
        .ok_or_else(bad)?;
    let notes = routines::notes(&v["notes"]).ok_or_else(bad)?;
    let version = v["version"]
        .as_u64()
        .filter(|n| (1..=i32::MAX as u64).contains(n))
        .ok_or_else(bad)?;
    let client = v["clientId"]
        .as_str()
        .filter(|s| (8..=80).contains(&s.encode_utf16().count()))
        .ok_or_else(bad)?;
    let activity_id = if finishing {
        if text(&v["timeZone"], 100).is_none_or(|s| s.is_empty()) {
            return Err(bad());
        }
        Some(
            v["activityId"]
                .as_str()
                .and_then(exercise_id)
                .ok_or_else(missing_workout)?,
        )
    } else {
        None
    };
    let mut tx = writer(write)?.begin().await.map_err(failed)?;
    let mut row = workouts::change(&mut tx, &user.id, "lock", id, None).await?;
    if row["code"] == "not_found" {
        if let Some(activity) = activity_id {
            // An accepted finish deletes the live row. Retries can still confirm the
            // already-owned saved activity, even after the client discarded its draft.
            let found = sqlx::query_scalar::<_, Option<Value>>(
                "SELECT public.kamille_api_fitness_details($1,$2,'UTC')",
            )
            .bind(&user.id)
            .bind(activity)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(failed)?;
            if found.is_some() {
                return Ok(Json(json!({"id":activity,"replayed":true})).into_response());
            }
        }
        return Err(missing_workout());
    }
    let doc = web_document(v["document"].clone()).ok_or_else(bad)?;
    if row["version"] != version
        && (row["clientId"] != client || row["clientBaseVersion"] != version)
    {
        let newer = web_document(row["document"].take()).ok_or_else(bad)?;
        let Some(combined) = merge(newer, &doc) else {
            return Ok((StatusCode::CONFLICT,Json(json!({"error":"The merged workout exceeds the workout limits.","code":"merge_over_limits"}))).into_response());
        };
        let data = json!({"version":row["version"],"document":combined});
        let saved = workouts::change(&mut tx, &user.id, "merge", id, Some(&data)).await?;
        let view = live_view(saved)?;
        tx.commit().await.map_err(failed)?;
        let reply = if finishing {
            json!({"error":"This workout changed on another device.","code":"version_conflict","workout":view})
        } else {
            json!({"conflict":true,"workout":view})
        };
        return Ok((StatusCode::CONFLICT, Json(reply)).into_response());
    }
    let reply = if let Some(activity) = activity_id {
        if row["activityId"] != json!(activity) {
            return Err(missing_workout());
        }
        let (groups, last) = completed(&doc).ok_or_else(bad)?;
        if groups.is_empty() {
            return Err(ApiError::Web(
                StatusCode::BAD_REQUEST,
                "Tick at least one set before finishing.",
            ));
        }
        let choice = v["endChoice"].as_str();
        let now = Utc::now();
        if !matches!(choice, Some("last-set" | "now"))
            && last
                .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
                .is_some_and(|t| now.signed_duration_since(t) > chrono::Duration::hours(3))
        {
            return Ok((StatusCode::CONFLICT,Json(json!({"error":"This workout has been open since the last set. End it at the last set, or end it now.","code":"confirm_end","lastTickAt":last}))).into_response());
        }
        let data = json!({"id":activity,"title":title,"notes":notes,"sport":"strength","visibility":workouts::visibility(&v["visibility"]),
    "startTime":null,"durationSec":null,"avgHr":null,"distanceM":null,"exercises":groups,
    "live":{"id":id,"version":version,"clientId":client,"now":workouts::stamp(now),"lastSetAt":if choice==Some("last-set"){last}else{None}}});
        workouts::log(&mut tx, &user.id, "finish", Some(id), data).await?
    } else {
        let data =
            json!({"title":title,"notes":notes,"version":version,"clientId":client,"document":doc});
        crate::live_editor::valid_draft(&data).ok_or_else(bad)?;
        let saved = editor(&mut tx, &user.id, "save", Some(id), Some(&data)).await?;
        Json(json!({"conflict":false,"workout":live_view(saved)?})).into_response()
    };
    if reply.status().is_success() {
        tx.commit().await.map_err(failed)?;
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tick_and_plan_survive_stale_saves() {
        let newer=web_document(json!({"exercises":[{"exerciseId":"2ff9b8dc-54a5-4040-83e4-a846efcb587d","key":"a","trackingType":"weight_reps","name":"Bench","sets":[{"key":"x","plan":{"reps":10}}]}]})).unwrap();
        let mut mine = newer.clone();
        mine["exercises"][0]["sets"][0]["completed"] = json!(true);
        mine["exercises"][0]["sets"][0]["weightKg"] = json!("40.00");
        let merged = merge(newer, &mine).unwrap();
        let (sets, _) = completed(&merged).unwrap();
        assert_eq!(sets[0]["sets"][0]["reps"], 10);
        assert_eq!(sets[0]["sets"][0]["weightKg"], "40.00");
    }
}
