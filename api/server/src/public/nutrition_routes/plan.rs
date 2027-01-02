use super::*;
pub(in crate::public) mod app;
use crate::{database::PREPARE, nutri_mutations::day, pagination::param};
use axum::extract::Query;
use chrono::{NaiveDate, Utc};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/nutrition/profile",
            get(crate::nutrition_profile::profile).put(save),
        )
        .route("/api/nutrition/strategy", get(strategy))
        .route("/api/nutrition/goals", put(save))
        .route("/api/nutrition/program", put(save))
        .route("/api/nutrition/check-ins", post(decide))
}

fn issue(message: &'static str) -> Response {
    ApiError::Web(StatusCode::BAD_REQUEST, message).into_response()
}
fn today(params: &[(String, String)]) -> Result<NaiveDate, Response> {
    param(params, "today")
        .and_then(day)
        .ok_or_else(|| issue("today must be YYYY-MM-DD"))
}
fn db(e: sqlx::Error) -> Response {
    safe(ApiError::database(e, "Failed to save nutrition plan"))
}

async fn decide(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let date = today(&params)?;
    let id = fields
        .get("id")
        .and_then(Value::as_str)
        .and_then(parse_uuid)
        .ok_or_else(bad)?;
    let decision = fields
        .get("decision")
        .and_then(Value::as_str)
        .filter(|d| matches!(*d, "accepted" | "kept" | "skipped"))
        .ok_or_else(bad)?;
    let mut tx = writer(pool)?.begin().await.map_err(db)?;
    let data = json!({"id":id,"decision":decision});
    let reply = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_nutrition_batch($1,$2,'decision',$3,NULL,$4)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(date)
    .bind(data)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    if reply["code"] == "not_found" {
        return Err(missing("Check-in not found"));
    }
    if reply["code"] == "unexecuted" {
        return Err(ApiError::Web(
            StatusCode::CONFLICT,
            "This check-in no longer matches your plan. Open the plan again.",
        )
        .into_response());
    }
    if reply["id"] != id.to_string() {
        return Err(failed());
    }
    // Mark just this decision's notification and enqueue the badge refresh
    // before committing. A failed enqueue rolls back the decision, too.
    let effect =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_read_check_in($1,$2,$3)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(id)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
    if !effect["queued"].is_boolean() {
        return Err(failed());
    }
    tx.commit().await.map_err(db)?;
    let saved = crate::nutrition_check_ins::decided(&reader, &user.id, id)
        .await
        .map_err(check_first)?;
    Ok(Json(saved).into_response())
}

fn goal(f: &Fields) -> Result<Value, Response> {
    let rate = if f.contains_key("ratePctPerWeek") {
        number(f, "ratePctPerWeek", 0., 2.).ok_or_else(bad)?
    } else {
        0.
    };
    let weight = match f.get("targetWeightKg") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_f64().ok_or_else(bad)?),
    };
    if weight.is_some_and(|v| !(20.0..=400.0).contains(&v)) {
        return Err(issue("Target weight must be between 20 and 400 kg"));
    }
    Ok(
        json!({"goalType":f.get("goalType"),"rateMilliPct":fixed(rate,3),"weightCentiKg":weight.map(|v|fixed(v,2))}),
    )
}

fn profile(f: &Fields) -> Result<Value, Response> {
    let height = number(f, "heightCm", 50., 250.).ok_or_else(bad)?;
    let mut data = json!({"sex":f.get("sex"),"birthYear":integer(f,"birthYear",2100),"heightTenths":fixed(height,1),"activityLevel":f.get("activityLevel")});
    for (k, max) in [
        ("initialExpenditureKcal", 8000),
        ("checkinDayOfWeek", 6),
        ("minValidDayKcal", 5000),
        ("timelineStartHour", 23),
        ("timelineEndHour", 23),
    ] {
        if let Some(value) = f.get(k) {
            data[k] = if k == "initialExpenditureKcal" && value.is_null() {
                Value::Null
            } else {
                json!(integer(f, k, max).ok_or_else(bad)?)
            };
        }
    }
    if data["timelineStartHour"].as_u64().unwrap_or(0)
        > data["timelineEndHour"].as_u64().unwrap_or(23)
    {
        return Err(issue("Timeline start must be before the end"));
    }
    Ok(data)
}

fn program(f: &Fields) -> Result<Value, Response> {
    let mode = f
        .get("mode")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "manual" | "coached"))
        .ok_or_else(bad)?;
    let protein_level = f
        .get("proteinLevel")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "low" | "moderate" | "high" | "extra_high"))
        .ok_or_else(bad)?;
    let split = f
        .get("macroSplit")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "low_fat" | "low_carb" | "balanced" | "keto"))
        .ok_or_else(bad)?;
    let mut summary = json!({"mode":mode,"proteinLevel":protein_level,"macroSplit":split});
    if mode == "coached" && !f.contains_key("targets") {
        return Ok(summary);
    }

    let targets = f
        .get("targets")
        .and_then(Value::as_object)
        .ok_or_else(bad)?;
    let kcal = integer(targets, "caloriesKcal", 8000)
        .filter(|c| *c >= 800)
        .ok_or_else(bad)?;
    let protein = number(targets, "proteinG", 0., 500.).ok_or_else(bad)?;
    let carbs = number(targets, "carbsG", 0., 1000.).ok_or_else(bad)?;
    let fat = number(targets, "fatG", 0., 500.).ok_or_else(bad)?;
    let fiber = if targets.contains_key("fiberG") {
        number(targets, "fiberG", 0., 200.).ok_or_else(bad)?
    } else {
        (14. * kcal as f64 / 1000.).round()
    };
    if (protein * 4. + carbs * 4. + fat * 9. - kcal as f64).abs() > kcal as f64 * 0.2 + 50. {
        return Err(issue("Macros must add up to the calorie target"));
    }
    if mode == "manual" {
        let round = |n: f64| (n * 100.).round() / 100.;
        summary["targets"] = json!({"caloriesKcal":kcal,"proteinG":round(protein),"carbsG":round(carbs),"fatG":round(fat),"fiberG":round(fiber)});
    }
    Ok(summary)
}

fn validated(kind: &str, date: NaiveDate, data: Value) -> Result<Value, Response> {
    let fields =
        serde_json::from_value::<crate::nutri_mutations::Fields>(data).map_err(|_| bad())?;
    let (_, _, data) =
        crate::nutri_mutations::part(kind, &date.to_string(), fields).ok_or_else(bad)?;
    Ok(data)
}

async fn strategy(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Web {
    let date = today(&params)?;
    let from = match param(&params, "range").unwrap_or("30d") {
        "30d" => date - chrono::Days::new(29),
        "90d" => date - chrono::Days::new(89),
        "all" => NaiveDate::MIN,
        _ => return Err(invalid(false, "range", "Expected 30d, 90d or all")),
    };
    let writer = writer(pool)?;
    // If a concurrent save or decision superseded the proposal between
    // our snapshot and refresh, load the current plan once more.
    for _ in 0..2 {
        let reply = crate::expenditure::plan_reads::read(
            &reader,
            &user.id,
            date,
            Some(from),
            Some(&writer.0),
        )
        .await?;
        if reply.status() != StatusCode::NO_CONTENT {
            return Ok(reply);
        }
    }
    Err(ApiError::Web(
        StatusCode::CONFLICT,
        "Your plan could not be refreshed. Check your nutrition settings and try again.",
    )
    .into_response())
}

async fn save(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let setup = uri.path() == "/api/nutrition/profile";
    let goals = uri.path() == "/api/nutrition/goals";
    let date = if setup {
        match fields.get("recordedOn") {
            None => Utc::now().date_naive(),
            Some(value) => value.as_str().and_then(day).ok_or_else(bad)?,
        }
    } else {
        today(&params)?
    };
    let settings = if setup {
        Some(validated("profile", date, profile(&fields)?)?)
    } else {
        None
    };
    let weight = if setup && fields.contains_key("currentWeightKg") {
        Some(fixed(
            number(&fields, "currentWeightKg", 20., 400.).ok_or_else(bad)?,
            2,
        ) as i32)
    } else {
        None
    };
    let nested = |key: &str| {
        fields
            .get(key)
            .map(|v| v.as_object().ok_or_else(bad))
            .transpose()
    };
    let goal_fields = if goals {
        Some(&fields)
    } else if setup {
        nested("goal")?
    } else {
        None
    };
    let goal_data = goal_fields
        .map(|f| validated("goals", date, goal(f)?))
        .transpose()?;
    let mut proposed = if setup {
        nested("program")?.map(program).transpose()?
    } else if goals {
        None
    } else {
        Some(program(&fields)?)
    };
    let mut tx = writer(pool)?.begin().await.map_err(db)?;
    let plan =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_direct_plan($1,$2,$3,$4,$5,$6)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(date)
            .bind(settings)
            .bind(weight)
            .bind(goal_data)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
    if plan["code"] == "hours" {
        return Err(issue("Timeline start must be before the end"));
    }
    if !plan["profile"].is_object()
        || (!goals && !setup && (plan["program"].is_null() || plan["goal"].is_null()))
    {
        return Err(issue(if goals {
            "Finish nutrition setup before choosing a goal"
        } else {
            "Finish nutrition setup before changing the plan"
        }));
    }
    if plan["recalculate"] == true {
        proposed = Some(plan["program"].clone())
    }
    save_program(
        &mut tx,
        &reader,
        &user.id,
        date,
        &plan,
        &mut proposed,
        weight,
    )
    .await?;
    tx.commit().await.map_err(db)?;
    let body = if setup {
        let read = crate::nutrition_profile::profile(State(reader), Extension(user))
            .await
            .map_err(check_first)?;
        let mut body = result(read, "Nutrition profile not found").await?;
        body["profile"] = plan["profile"].clone();
        body["prefill"]["heightCm"] = plan["profile"]["heightCm"].clone();
        body["goal"] = plan["goal"].clone();
        if let Some(p) = proposed {
            body["program"] = p
        }
        body
    } else if goals {
        plan["goal"].clone()
    } else {
        proposed.ok_or_else(failed)?
    };
    Ok(Json(body).into_response())
}

async fn save_program(
    tx: &mut sqlx::PgConnection,
    reader: &PgPool,
    user: &str,
    date: NaiveDate,
    plan: &Value,
    proposed: &mut Option<Value>,
    weight: Option<i32>,
) -> Result<(), Response> {
    if let Some(p) = proposed {
        let goal_id = plan["goal"]["id"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(|| issue("Add a goal before choosing a program"))?;
        if p["mode"] == "coached" {
            p["targets"] = crate::expenditure::coaching::for_program(
                reader,
                user,
                date,
                &plan["profile"],
                &plan["goal"],
                p,
                weight,
            )
            .await
            .map_err(|r| Contract::Web.repeat(r, Repeat::Safe))?;
        }
        let program_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT public.kamille_api_direct_program($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(date)
        .bind(goal_id)
        .bind(p["mode"].as_str())
        .bind(p["proteinLevel"].as_str())
        .bind(p["macroSplit"].as_str())
        .bind(&p["targets"])
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;
        p["id"] = json!(program_id);
        p["goalId"] = json!(goal_id);
        p["effectiveFrom"] = json!(date);
    }
    Ok(())
}
