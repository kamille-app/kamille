//! The same target calculation serves first setup, plan changes and the
//! weekly proposal. A pending check-in always uses the current program.
use super::*;
use serde_json::Value;
use uuid::Uuid;

fn targets(expenditure: f64, kg: f64, sex: &str, goal: &Value, program: &Value) -> Option<Value> {
    let kg = kg.max(1.);
    let rate = goal["ratePctPerWeek"].as_f64()?.max(0.);
    let pct = match goal["goalType"].as_str()? {
        "gain" => rate.min(0.5),
        "lose" => -rate.min(1.),
        "maintain" => 0.,
        _ => return None,
    };
    let kcal = (expenditure + pct / 100. * kg * 7700. / 7.)
        .round()
        .max(if sex == "male" { 1500. } else { 1200. });
    let fiber = (14. * kcal / 1000.).round();
    let split = program["macroSplit"].as_str()?;
    let (protein, mut fat, mut carbs) = if program["mode"] == "manual" {
        let t = &program["targets"];
        let original =
            t["proteinG"].as_f64()? * 4. + t["carbsG"].as_f64()? * 4. + t["fatG"].as_f64()? * 9.;
        if original <= 0. {
            (0., 0., 0.)
        } else {
            let scale = kcal / original;
            let protein = (t["proteinG"].as_f64()? * scale).round();
            let fat = (t["fatG"].as_f64()? * scale).round();
            (
                protein,
                fat,
                ((kcal - protein * 4. - fat * 9.) / 4.).round().max(0.),
            )
        }
    } else {
        let protein_per_kg = match program["proteinLevel"].as_str()? {
            "low" => 1.2,
            "moderate" => 1.6,
            "high" => 2.,
            "extra_high" => 2.4,
            _ => return None,
        };
        let fraction = match split {
            "balanced" => 0.3,
            "low_fat" => 0.2,
            "low_carb" => 0.45,
            "keto" => 0.7,
            _ => return None,
        };
        let mut protein = (protein_per_kg * kg).round();
        let minimum = (0.5 * kg).round();
        let mut fat = (fraction * kcal / 9.).round().max(minimum);
        if protein * 4. + fat * 9. > kcal {
            fat = minimum;
            if protein * 4. + fat * 9. > kcal {
                protein = ((kcal - fat * 9.) / 4.).floor().max(0.);
            }
        }
        (
            protein,
            fat,
            ((kcal - protein * 4. - fat * 9.) / 4.).round().max(0.),
        )
    };
    if program["mode"] == "coached" && split == "keto" && carbs > 40. {
        fat += ((carbs - 40.) * 4. / 9.).round();
        carbs = 40.;
    }
    Some(
        json!({"caloriesKcal":kcal as i32,"proteinG":protein,"fatG":fat,"carbsG":carbs,"fiberG":fiber}),
    )
}

#[cfg(feature = "native-auth")]
pub(crate) async fn for_program(
    pool: &PgPool,
    user: &str,
    day: NaiveDate,
    profile: &Value,
    goal: &Value,
    program: &Value,
    weight: Option<i32>,
) -> Result<Value, Response> {
    let failed = |error| ApiError::database(error, "Failed to load nutrition plan").into_response();
    let invalid = || {
        ApiError::Web(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to calculate targets",
        )
        .into_response()
    };
    let zone = sqlx::query_scalar::<_, Option<String>>(
        "SELECT preferences->>'timezone' FROM user_preferences WHERE user_id=$1",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(failed)?
    .flatten();
    let p = Profile {
        sex: profile["sex"].as_str().ok_or_else(invalid)?.to_string(),
        birth_year: profile["birthYear"].as_i64().ok_or_else(invalid)? as i32,
        height_cm: profile["heightCm"].as_f64().ok_or_else(invalid)?,
        activity_level: profile["activityLevel"]
            .as_str()
            .ok_or_else(invalid)?
            .to_string(),
        initial_expenditure_kcal: profile["initialExpenditureKcal"].as_i64().map(|n| n as i32),
        min_valid_day_kcal: profile["minValidDayKcal"].as_i64().ok_or_else(invalid)? as i32,
        zone,
    };
    let fallback = day.max((Utc::now() - TimeDelta::hours(12)).date_naive());
    let open = match p.zone.as_deref() {
        Some(zone) => match day_for(pool, user, Some(zone)).await {
            Ok((d, _)) => d,
            Err(e) if e.status() == StatusCode::NO_CONTENT => fallback,
            Err(_) => return Err(invalid()),
        },
        None => fallback,
    };
    let food = intake(pool, user, day, open, p.min_valid_day_kcal)
        .await
        .map_err(failed)?;
    // This read uses the reader role. Overlay the uncommitted weigh-in at
    // noon so the provider cutoff also sees the first Kamille measurement.
    let weights = weight_snapshot(pool, user, weight.map(|w| (day, w)), true)
        .await
        .map_err(failed)?
        .ok_or_else(invalid)?;
    let reference = trend_series(weights.clone())
        .last_key_value()
        .map_or(70., |(_, kg)| *kg);
    let result = estimate(&p, day, open, day, weights, food).ok_or_else(invalid)?;
    targets(
        result.current.expenditure_kcal,
        reference,
        &p.sex,
        goal,
        program,
    )
    .ok_or_else(invalid)
}

pub(super) struct Proposal<'a> {
    pub scheduled: Option<NaiveDate>,
    pub today: NaiveDate,
    pub estimate: &'a Estimate,
    pub reference: Option<f64>,
    pub goal: &'a Value,
    pub program: &'a Value,
    pub sex: &'a str,
}
impl Proposal<'_> {
    pub(super) async fn refresh(self, writer: &PgPool, user: &str) -> Result<Value, sqlx::Error> {
        let current = &self.estimate.current;
        let hold = current.logged_days < 5
            || current.weigh_in_days < 2
            || current.confidence != "updating";
        let proposed = if hold {
            self.program["targets"].clone()
        } else {
            targets(
                current.expenditure_kcal,
                self.reference.unwrap_or(70.),
                self.sex,
                self.goal,
                self.program,
            )
            .ok_or(sqlx::Error::RowNotFound)?
        };
        let previous = self
            .estimate
            .points
            .iter()
            .rev()
            .nth(7)
            .filter(|p| p.date == self.today - Days::new(7))
            .map_or(current.expenditure_kcal, |p| p.expenditure_kcal);
        let id = self.program["id"]
            .as_str()
            .and_then(crate::parse_uuid)
            .ok_or(sqlx::Error::RowNotFound)?;
        let mut reply=sqlx::query_scalar::<_,Option<Value>>(
          "SELECT public.kamille_api_pending_check_in($1,$2,$3,$4,$5,$6,$7,$8,$9::text::numeric,$10)"
        ).bind(user).bind(Uuid::new_v4()).bind(id).bind(self.scheduled)
        .bind(current.logged_days as i32).bind(current.weigh_in_days as i32)
        .bind(previous as i32).bind(current.expenditure_kcal as i32)
        .bind(self.reference.map(|kg|format!("{kg:.2}"))).bind(proposed)
        .persistent(*PREPARE).fetch_one(writer).await?.unwrap_or(Value::Null);
        if !reply.is_null() {
            reply["recommendHold"] = json!(hold);
        }
        Ok(reply)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjustments_use_the_rate_cap_and_respect_the_floor() {
        let mut goal = json!({"goalType":"lose","ratePctPerWeek":2});
        let mut program = json!({"mode":"coached","macroSplit":"balanced","proteinLevel":"high"});
        let t = targets(2000., 80., "male", &goal, &program).unwrap();
        assert_eq!(t["caloriesKcal"], 1500);
        assert_eq!(t["proteinG"].as_f64(), Some(160.));
        goal["goalType"] = json!("gain");
        let t = targets(2000., 80., "male", &goal, &program).unwrap();
        assert_eq!(t["caloriesKcal"], 2440);
        program["macroSplit"] = json!("keto");
        let t = targets(2700., 75., "female", &goal, &program).unwrap();
        assert!(t["carbsG"].as_f64().unwrap() <= 40.);
        program["mode"] = json!("manual");
        program["targets"] = json!({"proteinG":100,"carbsG":175,"fatG":100});
        let t = targets(2000., 80., "female", &goal, &program).unwrap();
        assert_eq!(t["proteinG"].as_f64(), Some(122.));
    }
}
