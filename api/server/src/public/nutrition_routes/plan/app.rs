use super::*;
use crate::public::effects::AppInput;

fn reject() -> Response {
    invalid(true, "", "Check the nutrition plan details.")
}
fn conflict(code: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({"error":{"code":code,"message":"Reload the current plan and try again."}})),
    )
        .into_response()
}
fn error(e: sqlx::Error) -> Response {
    match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("K0002") => conflict("idempotency_key_reused"),
        Some("K0004") => crate::not_found("Check-in not found."),
        Some("22023") => reject(),
        _ => ApiError::mobile(e).into_response(),
    }
}

fn targets(v: &Value) -> Value {
    let mut t = json!({"caloriesKcal":v["caloriesKcal"],"proteinG":v["proteinGrams"],"carbsG":v["carbsGrams"],"fatG":v["fatGrams"]});
    if !v["fiberGrams"].is_null() {
        t["fiberG"] = v["fiberGrams"].clone();
    }
    t
}

fn settings(v: &Value, date: NaiveDate) -> Result<Value, Response> {
    let mut f = Fields::new();
    for name in ["sex", "birthYear", "heightCm", "activityLevel"] {
        f.insert(name.into(), v[name].clone());
    }
    for (app, web) in [
        ("startingExpenditureKcal", "initialExpenditureKcal"),
        ("minimumDayKcal", "minValidDayKcal"),
        ("dayStartHour", "timelineStartHour"),
        ("dayEndHour", "timelineEndHour"),
    ] {
        if let Some(field) = v.get(app) {
            f.insert(web.into(), field.clone());
        }
    }
    if let Some(weekday) = v.get("checkInWeekday") {
        let k = [
            "sunday",
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
        ]
        .iter()
        .position(|s| weekday == *s)
        .ok_or_else(reject)?;
        f.insert("checkinDayOfWeek".into(), json!(k));
    }
    validated("profile", date, profile(&f)?)
}
fn app_goal(v: &Value, date: NaiveDate) -> Result<Value, Response> {
    let data = json!({"goalType":v["type"],"ratePctPerWeek":v["ratePercentPerWeek"],"targetWeightKg":v["targetWeightKg"]});
    validated("goals", date, goal(data.as_object().ok_or_else(reject)?)?)
}
fn app_program(v: &Value) -> Result<Value, Response> {
    let mut f = v.as_object().ok_or_else(reject)?.clone();
    f.remove("targets");
    if !v["targets"].is_null() {
        f.insert("targets".into(), targets(&v["targets"]));
    }
    program(&f)
}
/// The change is saved, and `failure` is what came of reading it again. Sent again with
/// its key, the change is not made twice.
fn unseen(failure: Response) -> Response {
    if contract::busy(&failure).is_some() {
        return Contract::App.busy(Repeat::Safe);
    }
    tracing::warn!("a saved plan could not be read again");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error":{"code":"internal_error",
            "message":"Your change is saved, but your plan cannot be shown right now."}})),
    )
        .into_response()
}

pub(in crate::public) async fn change<const K: bool, const B: bool>(
    reader: &PgPool,
    pool: &PgPool,
    user: &str,
    id: Option<&str>,
    input: &AppInput<K, B>,
) -> Web {
    let (key, hash) = input.receipt.as_ref().ok_or_else(reject)?;
    let query = url::form_urlencoded::parse(input.query.as_bytes())
        .into_owned()
        .collect::<Vec<_>>();
    let (date, _) = crate::mobile_day(reader, user, param(&query, "timeZone")).await?;
    let f = &input.fields;
    let mut tx = pool.begin().await.map_err(error)?;
    let replay;
    let mut reply = if let Some(raw) = id {
        let id = parse_uuid(raw).ok_or_else(|| crate::not_found("Check-in not found."))?;
        let mut shown = targets(f.get("proposedTargets").ok_or_else(reject)?);
        shown["scheduledFor"] = json!(
            f.get("date")
                .and_then(Value::as_str)
                .and_then(day)
                .ok_or_else(reject)?
        );
        let data = json!({"decision":f.get("decision"),"shown":shown});
        let result = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_mobile_plan($1,$2,'decision',$3,$4,$5,$6,$7)",
        )
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(date)
        .bind(data)
        .bind(key)
        .bind(hash)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(error)?;
        if result["code"] == "unexecuted" {
            let current = crate::recipe_reads::direct::app_decision(reader, user, id, true)
                .await
                .map_err(safe)?;
            return Err((StatusCode::CONFLICT, Json(json!({"error":{"code":"version_conflict","message":"This check-in changed since you saw it. Look at it again.","details":{"current":current}}}))).into_response());
        }
        replay = result["replayed"].as_bool().ok_or_else(failed)?;
        if !replay {
            let effect =
                sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_read_check_in($1,$2,$3)")
                    .bind(user)
                    .bind(Uuid::new_v4())
                    .bind(id)
                    .persistent(*PREPARE)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(error)?;
            if !effect["queued"].is_boolean() {
                return Err(failed());
            }
        }
        tx.commit().await.map_err(error)?;
        Json(
            crate::recipe_reads::direct::app_decision(reader, user, id, false)
                .await
                .map_err(|e| unseen(e.into_response()))?,
        )
        .into_response()
    } else {
        let profile = f
            .get("profile")
            .map(|v| settings(v, date))
            .transpose()
            .map_err(|_| reject())?;
        let goal = f
            .get("goal")
            .map(|v| app_goal(v, date))
            .transpose()
            .map_err(|_| reject())?;
        let mut proposed = f
            .get("program")
            .map(app_program)
            .transpose()
            .map_err(|_| reject())?;
        let weight = if f.contains_key("currentWeightKg") {
            Some(fixed(
                number(f, "currentWeightKg", 20., 400.).ok_or_else(reject)?,
                2,
            ) as i32)
        } else {
            None
        };
        if weight.is_none() && profile.is_none() && goal.is_none() && proposed.is_none() {
            return Err(reject());
        }
        let result = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_app_plan($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(key)
        .bind(hash)
        .bind(date)
        .bind(profile)
        .bind(weight)
        .bind(goal)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(error)?;
        if result.get("code").is_some() {
            return Err(reject());
        }
        replay = result["replayed"].as_bool().ok_or_else(failed)?;
        if !replay {
            let plan = &result["plan"];
            if plan["goal"].is_null()
                || (plan["program"].is_null() && proposed.is_none())
                || (result["setup"] == true
                    && weight.is_none()
                    && crate::expenditure::weight_snapshot(reader, user, None, true)
                        .await
                        .map_err(error)?
                        .is_none_or(|s| s.is_empty()))
            {
                return Err(reject());
            }
            if proposed.is_none() && plan["recalculate"] == true {
                proposed = Some(plan["program"].clone());
            }
            save_program(&mut tx, reader, user, date, plan, &mut proposed, weight)
                .await
                .map_err(|r| {
                    if r.status().is_client_error() {
                        reject()
                    } else if contract::busy(&r).is_some() {
                        r
                    } else {
                        failed()
                    }
                })?;
        }
        tx.commit().await.map_err(error)?;
        // Another change can come in between, so look once more, as the website does.
        let mut shown = StatusCode::NO_CONTENT.into_response();
        for _ in 0..2 {
            shown = crate::expenditure::plan_reads::read(reader, user, date, None, Some(pool))
                .await
                .unwrap_or_else(|failure| failure);
            if shown.status() != StatusCode::NO_CONTENT {
                break;
            }
        }
        shown
    };
    if reply.status() != StatusCode::OK {
        return Err(unseen(reply));
    }
    if replay {
        reply.headers_mut().insert(
            "idempotency-replayed",
            axum::http::HeaderValue::from_static("true"),
        );
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, http::header::RETRY_AFTER};

    /// The database is busy when a saved change is read again, or something else fails then.
    #[tokio::test]
    async fn a_saved_change_that_cannot_be_shown_says_so() {
        // The request has a key, so it can be sent again.
        let busy = unseen(Contract::App.busy(Repeat::CheckFirst));
        assert_eq!(busy.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(busy.headers().contains_key(RETRY_AFTER));
        // Two other changes came in between.
        let other = unseen(StatusCode::NO_CONTENT.into_response());
        assert_eq!(other.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let said = to_bytes(other.into_body(), 1000).await.unwrap();
        let said: Value = serde_json::from_slice(&said).unwrap();
        let message = said["error"]["message"].as_str().unwrap();
        assert!(message.starts_with("Your change is saved"), "{message}");
    }
}
