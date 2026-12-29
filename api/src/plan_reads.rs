//! Both screens refresh a pending check-in, even outside its scheduled week.
//! Only answer when the original handler has no check-in work to do.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Datelike, Days, NaiveDate, TimeDelta, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use super::{JS_SPACE, Profile, Series, estimate, intake, trend_series};
use crate::{ApiError, User, database::PREPARE, due_tasks::day_for, pagination::param};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/nutrition/plan", get(plan))
        .route("/api/nutrition/strategy", get(strategy))
}

fn handoff() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

pub(crate) async fn plan(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, Response> {
    let (today, _) = day_for(&pool, &user.id, param(&params, "timeZone")).await?;
    read(&pool, &user.id, today, None, None).await
}

async fn strategy(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, Response> {
    let raw = param(&params, "today").unwrap_or_default();
    let Some(today) = raw
        .parse::<NaiveDate>()
        .ok()
        .filter(|d| raw.len() == 10 && !raw.starts_with("00") && d.to_string() == raw)
    else {
        return Err(
            ApiError::Web(StatusCode::BAD_REQUEST, "today must be YYYY-MM-DD").into_response(),
        );
    };
    // Keep outlying calendar arithmetic and ArkType issues on the web handler.
    if !(1900..=2100).contains(&today.year()) {
        return Ok(handoff());
    }
    let from = match param(&params, "range").unwrap_or("30d") {
        "30d" => today - Days::new(29),
        "90d" => today - Days::new(89),
        "all" => NaiveDate::MIN,
        _ => return Ok(handoff()),
    };
    read(&pool, &user.id, today, Some(from), None).await
}

#[derive(FromRow)]
struct Setup {
    #[sqlx(flatten)]
    profile: Profile,
    weekday: i32,
    start_hour: i32,
    end_hour: i32,
}

impl Setup {
    fn present(&self, mobile: bool) -> Value {
        let p = &self.profile;
        let mut value = json!({
            "sex": p.sex, "birthYear": p.birth_year, "heightCm": p.height_cm,
            "activityLevel": p.activity_level
        });
        if mobile {
            let names = [
                "sunday",
                "monday",
                "tuesday",
                "wednesday",
                "thursday",
                "friday",
                "saturday",
            ];
            value["startingExpenditureKcal"] = json!(p.initial_expenditure_kcal);
            value["checkInWeekday"] = json!(names[self.weekday as usize]);
            value["minimumDayKcal"] = json!(p.min_valid_day_kcal);
            value["dayStartHour"] = json!(self.start_hour);
            value["dayEndHour"] = json!(self.end_hour);
        } else {
            value["initialExpenditureKcal"] = json!(p.initial_expenditure_kcal);
            value["checkinDayOfWeek"] = json!(self.weekday);
            value["minValidDayKcal"] = json!(p.min_valid_day_kcal);
            value["timelineStartHour"] = json!(self.start_hour);
            value["timelineEndHour"] = json!(self.end_hour);
        }
        value
    }
}

#[derive(FromRow)]
struct Schedule {
    unit: String,
    program: Option<Value>,
    wait_start: Option<NaiveDate>,
    last_scheduled: Option<NaiveDate>,
    pending: bool,
    tied: bool,
}

impl Schedule {
    // Sunday starts the week. Passing the seven-day wait midweek can make
    // an earlier weekday due immediately. A decision covers its entire week.
    fn next(&self, today: NaiveDate, weekday: i32) -> NaiveDate {
        for ahead in 0..21 {
            let day = today + Days::new(ahead);
            let offset = day.weekday().num_days_from_sunday() as i32 - weekday;
            if offset >= 0
                && self
                    .wait_start
                    .is_none_or(|start| (day - start).num_days() >= 7)
                && self
                    .last_scheduled
                    .is_none_or(|last| day - Days::new(offset as u64) > last)
            {
                return day;
            }
        }
        today + Days::new(21)
    }

    fn mobile_program(&self) -> Option<Value> {
        let p = self.program.as_ref()?;
        let t = &p["targets"];
        Some(json!({
            "mode": p["mode"], "proteinLevel": p["proteinLevel"], "macroSplit": p["macroSplit"],
            "startedOn": p["effectiveFrom"], "targets": {
                "caloriesKcal": t["caloriesKcal"], "proteinGrams": t["proteinG"],
                "carbsGrams": t["carbsG"], "fatGrams": t["fatG"], "fiberGrams": t["fiberG"]
            }
        }))
    }
}

async fn schedule(pool: &mut sqlx::PgConnection, user: &str) -> Result<Schedule, sqlx::Error> {
    // A program's goal FK does not imply ownership. Only a program created
    // after the latest decision must start a new seven-day wait.
    sqlx::query_as::<_, Schedule>(
        "WITH decisions AS (
             SELECT scheduled_for, decided_at FROM nutrition_check_ins
              WHERE user_id = $1 AND status <> 'pending'
              ORDER BY scheduled_for DESC FETCH FIRST 1 ROW WITH TIES
         )
         SELECT CASE WHEN u.fitness_weight_unit = 'lbs' THEN 'lbs' ELSE 'kg' END AS unit,
                CASE WHEN r.id IS NOT NULL THEN jsonb_build_object(
                    'id', r.id, 'goalId', r.goal_id, 'mode', r.mode,
                    'proteinLevel', r.protein_level, 'macroSplit', r.macro_split,
                    'effectiveFrom', r.effective_from, 'targets', jsonb_build_object(
                        'caloriesKcal', r.target_calories_kcal,
                        'proteinG', coalesce(nullif(r.target_protein_g, 'NaN'::numeric), 0),
                        'carbsG', coalesce(nullif(r.target_carbs_g, 'NaN'::numeric), 0),
                        'fatG', coalesce(nullif(r.target_fat_g, 'NaN'::numeric), 0),
                        'fiberG', coalesce(nullif(r.target_fiber_g, 'NaN'::numeric), 0)
                    )) END AS program,
                CASE WHEN date_trunc('milliseconds', r.created_at) <= date_trunc('milliseconds', d.decided_at)
                     THEN NULL ELSE r.effective_from END AS wait_start,
                d.scheduled_for AS last_scheduled, d.tied,
                EXISTS (SELECT 1 FROM nutrition_check_ins WHERE user_id = $1 AND status = 'pending') AS pending
           FROM (SELECT max(scheduled_for) AS scheduled_for, max(decided_at) AS decided_at,
                        count(*) > 1 AS tied FROM decisions) d
           LEFT JOIN user_preferences u ON u.user_id = $1
           LEFT JOIN nutrition_programs r ON r.user_id = $1 AND r.is_active
            AND EXISTS (SELECT 1 FROM nutrition_goals g WHERE g.id = r.goal_id AND g.user_id = $1)",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
}

#[derive(FromRow)]
struct Goal {
    id: Uuid,
    kind: String,
    rate: f64,
    target: Option<f64>,
    start: NaiveDate,
    end: Option<NaiveDate>,
    tied: bool,
}

fn start_point(series: &Series, day: NaiveDate) -> Option<(NaiveDate, f64)> {
    series
        .range(..=day)
        .next_back()
        .filter(|(date, _)| (day - **date).num_days() <= 14)
        .or_else(|| {
            series
                .range(day..)
                .next()
                .filter(|(date, _)| (**date - day).num_days() <= 14)
        })
        .map(|(&date, &kg)| (date, kg))
}

impl Goal {
    fn present(&self, mobile: bool) -> Value {
        if mobile {
            json!({"type": self.kind, "ratePercentPerWeek": self.rate,
                   "targetWeightKg": self.target, "startedOn": self.start})
        } else {
            json!({"id": self.id, "goalType": self.kind, "ratePctPerWeek": self.rate,
                   "targetWeightKg": self.target, "startedOn": self.start})
        }
    }

    fn direction(&self) -> f64 {
        match self.kind.as_str() {
            "lose" => -1.0,
            "gain" => 1.0,
            _ => 0.0,
        }
    }

    fn at_goal(&self, kg: f64) -> bool {
        self.direction() != 0.0
            && self
                .target
                .is_some_and(|t| (kg - t) * self.direction() >= -0.05)
    }

    fn reached(&self, series: &Series) -> bool {
        let Some((date, kg)) = start_point(series, self.start) else {
            return false;
        };
        !self.at_goal(kg)
            && series
                .range(date..)
                .take_while(|(d, _)| self.end.is_none_or(|end| **d <= end))
                .any(|(&d, &weight)| d > date && self.at_goal(weight))
    }

    fn past(&self, end: NaiveDate, series: &Series, mobile: bool) -> Value {
        let start = start_point(series, self.start).filter(|(day, _)| *day <= end);
        let last = series.range(..=end).next_back().filter(|(date, _)| {
            start.is_some_and(|(first, _)| **date > first) && (end - **date).num_days() <= 14
        });
        let mut row = json!({
            "targetWeightKg": self.target, "startedOn": self.start, "endedOn": end,
            "startWeightKg": start.map(|(_, kg)| kg), "endWeightKg": last.map(|(_, kg)| kg),
            "reached": self.reached(series)
        });
        row[if mobile { "type" } else { "goalType" }] = json!(self.kind);
        row
    }

    fn progress(
        &self,
        series: &Series,
        today: NaiveDate,
        mobile: bool,
        coaching: Option<(f64, f64, f64)>,
    ) -> Value {
        let start = start_point(series, self.start).map(|(_, kg)| kg);
        let (date, now) = series.last_key_value().map(|(&d, &kg)| (d, kg)).unzip();
        let cap = match self.kind.as_str() {
            "lose" => 1.0,
            "gain" => 0.5,
            _ => 0.0,
        };
        let rate = self.rate.clamp(0.0, cap);
        // JSON.stringify normalizes negative zero on a paused loss goal.
        let signed = if rate == 0.0 {
            0.0
        } else {
            self.direction() * rate / 100.0
        };
        let weeks = self
            .target
            .zip(now)
            .filter(|_| signed != 0.0)
            .map(|(target, kg)| (target / kg).ln() / signed.ln_1p());
        let from = today - Days::new(13);
        let since = from.max(self.start);
        let moving_away = start_point(series, since).zip(date.zip(now)).is_some_and(
            |((base, kg), (day, latest))| {
                (day - base.max(since)).num_days() >= 7 && (latest - kg) * self.direction() < -0.2
            },
        );
        let floor = coaching.is_some_and(|(kcal, reference, minimum)| {
            (kcal + signed * reference.max(1.0) * 7700.0 / 7.0).round() < minimum
        });
        let reason = if self.kind == "maintain" {
            Some("maintaining")
        } else if self.target.is_none() {
            Some("no_goal_weight")
        } else if now.is_some_and(|kg| self.at_goal(kg)) {
            Some(if start.is_some_and(|kg| self.at_goal(kg)) {
                "other_side"
            } else {
                "reached"
            })
        } else if series.range(from..).nth(1).is_none() {
            Some("few_weigh_ins")
        } else if moving_away {
            Some("moving_away")
        } else if floor {
            Some("calorie_floor")
        } else if weeks.is_none_or(|n| n > 260.0) {
            Some("slow_rate")
        } else {
            None
        };
        let estimated = weeks
            .filter(|_| reason.is_none())
            .map(|n| today + Days::new((n * 7.0).ceil() as u64));
        let mut value = json!({
            "startedOn": self.start, "startWeightKg": start, "trendWeightKg": now,
            "estimatedOn": estimated, "noEstimate": reason
        });
        if !mobile {
            value["trendOn"] = json!(date);
            value["ratePctPerWeek"] = json!(rate);
            value["weeklyChangeKg"] = json!(now.map(|kg| signed * kg));
        }
        value
    }
}

// Rate changes and unreached target revisions continue a single run. Keep
// the active row's own startedOn for the plan, even if its run began earlier.
fn runs(rows: Vec<Goal>, series: &Series) -> Vec<Goal> {
    let mut result: Vec<Goal> = Vec::new();
    for mut row in rows {
        if row.end.is_some_and(|end| end <= row.start) {
            continue;
        }
        if let Some(last) = result.last()
            && last.kind == row.kind
            && (last.target == row.target || !last.reached(series))
        {
            row.start = last.start;
            result.pop();
        }
        result.push(row);
    }
    result
}

fn targets(value: &Value) -> Option<Value> {
    let mut result = json!({});
    for key in ["caloriesKcal", "proteinG", "carbsG", "fatG", "fiberG"] {
        if !value[key].is_number() {
            return None;
        }
        result[key] = value[key].clone();
    }
    Some(result)
}

async fn history(
    pool: &PgPool,
    user: &str,
    direct: bool,
) -> Result<Option<Vec<Value>>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (Value, bool)>(
        r#"SELECT jsonb_build_object(
                   'id', id, 'scheduledFor', scheduled_for, 'status', status,
                   'adherenceLoggedDays', adherence_logged_days,
                   'adherenceWeighInDays', adherence_weigh_in_days,
                   'previousExpenditureKcal', coalesce(nullif(previous_expenditure_kcal, 'NaN'::numeric), 0),
                   'newExpenditureKcal', coalesce(nullif(new_expenditure_kcal, 'NaN'::numeric), 0),
                   'trendWeightKg', nullif(trend_weight_kg, 'NaN'::numeric),
                   'previousTargets', previous_targets, 'proposedTargets', proposed_targets,
                   'appliedTargets', applied_targets, 'recommendHold', status IN ('kept','skipped'),
                   'decidedAt', to_char(decided_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
               ), count(*) OVER (PARTITION BY scheduled_for) > 1
             FROM nutrition_check_ins WHERE user_id = $1 AND status <> 'pending'
            ORDER BY scheduled_for DESC,id DESC LIMIT 12"#,
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(mut row, tied)| {
            for key in ["previousTargets", "proposedTargets", "appliedTargets"] {
                row[key] = targets(&row[key]).unwrap_or(Value::Null);
            }
            (direct || !tied).then_some(row)
        })
        .collect())
}

async fn height(pool: &PgPool, user: &str) -> Result<(Option<f64>, bool), sqlx::Error> {
    sqlx::query_as(
        r#"SELECT min(cm)::float8, min(cm) IS DISTINCT FROM max(cm)
             FROM (SELECT coalesce(nullif(m.value, 'NaN'::numeric), 0) AS cm
                     FROM fitness_progress_entries e
                     JOIN fitness_progress_measurements m ON m.entry_id = e.id
                    WHERE e.user_id = $1 AND e.deleted_at IS NULL AND m.kind = 'length'
                      AND lower(btrim(m.name, $2) COLLATE "C") = 'height'
                      AND e.recorded_at >= timestamp '1970-01-01'
                    ORDER BY date_trunc('milliseconds', e.recorded_at) DESC
                    FETCH FIRST 1 ROW WITH TIES) latest"#,
    )
    .bind(user)
    .bind(JS_SPACE)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
}

fn rounded(kg: f64) -> f64 {
    (kg * 100.0).round() / 100.0
}

// A chart start is supplied only by the website. Progress always uses
// the complete rounded trend, even when the visible chart covers 30 days.
pub(crate) async fn read(
    pool: &PgPool,
    user: &str,
    today: NaiveDate,
    from: Option<NaiveDate>,
    writer: Option<&PgPool>,
) -> Result<Response, Response> {
    Ok(
        match calculate(pool, user, today, from, writer, false).await? {
            Some(body) => Json(body).into_response(),
            None => handoff(),
        },
    )
}

#[cfg(feature = "native-auth")]
pub(crate) struct WorkerPlans(pub PgPool, pub PgPool);

#[cfg(feature = "native-auth")]
impl kamille_api::jobs::check_ins::Plans for WorkerPlans {
    async fn refresh(&self, user: &str, today: NaiveDate) -> Result<Option<(Uuid, NaiveDate)>, ()> {
        let body = calculate(&self.0, user, today, Some(today), Some(&self.1), true)
            .await
            .map_err(|_| ())?
            .ok_or(())?;
        let row = &body["checkIn"];
        if row.is_null() {
            return Ok(None);
        }
        Ok(Some((
            row["id"].as_str().and_then(crate::parse_uuid).ok_or(())?,
            row["scheduledFor"]
                .as_str()
                .ok_or(())?
                .parse()
                .map_err(|_| ())?,
        )))
    }
}

async fn calculate(
    pool: &PgPool,
    user: &str,
    today: NaiveDate,
    from: Option<NaiveDate>,
    writer: Option<&PgPool>,
    refresh_only: bool,
) -> Result<Option<Value>, Response> {
    let mobile = from.is_none();
    let failed = |error| {
        if mobile {
            ApiError::mobile(error)
        } else {
            ApiError::database(error, "Failed to load nutrition strategy")
        }
        .into_response()
    };
    // Bun loads this configuration together. A concurrent plan save must
    // never pair the previous program with the new goal.
    let mut snapshot = pool.begin().await.map_err(failed)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *snapshot)
        .await
        .map_err(failed)?;
    let setup = sqlx::query_as::<_, Setup>(
        "SELECT p.sex, p.birth_year, coalesce(nullif(p.height_cm,'NaN'::numeric),0)::float8 AS height_cm,
                p.activity_level, p.initial_expenditure_kcal, p.min_valid_day_kcal,
                p.checkin_day_of_week AS weekday, p.timeline_start_hour AS start_hour,
                p.timeline_end_hour AS end_hour, u.preferences ->> 'timezone' AS zone
           FROM nutrition_profiles p LEFT JOIN user_preferences u ON u.user_id = p.user_id
          WHERE p.user_id = $1",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_optional(&mut *snapshot)
    .await
    .map_err(failed)?;
    let schedule = schedule(&mut snapshot, user).await.map_err(failed)?;
    let goals = sqlx::query_as::<_, Goal>(
        "SELECT id, goal_type AS kind, coalesce(nullif(target_rate_pct_per_week,'NaN'::numeric),0)::float8 AS rate,
                nullif(target_weight_kg,'NaN'::numeric)::float8 AS target, started_on AS start,
                CASE WHEN NOT is_active THEN coalesce(ended_on, started_on) END AS \"end\",
                count(*) OVER (PARTITION BY started_on, created_at) > 1 AS tied
           FROM nutrition_goals WHERE user_id = $1 ORDER BY started_on, created_at,id",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_all(&mut *snapshot)
    .await
    .map_err(failed)?;
    snapshot.commit().await.map_err(failed)?;
    if goals
        .iter()
        .any(|g| (g.tied && writer.is_none()) || g.target.is_some_and(|kg| kg <= 0.0))
    {
        return Ok(None);
    }
    let active = goals.iter().find(|g| g.end.is_none());
    let mut next = None;
    let mut pending = None;
    if let Some(setup) = &setup
        && active.is_some()
        && schedule.program.is_some()
    {
        let day = schedule.next(today, setup.weekday);
        if schedule.pending || day == today {
            let Some(pool) = writer else {
                return Ok(None);
            };
            let offset = today.weekday().num_days_from_sunday() as i32 - setup.weekday;
            let scheduled = (today == day && offset >= 0).then(|| today - Days::new(offset as u64));
            pending = Some((pool, scheduled));
        } else if schedule.tied && writer.is_none() {
            return Ok(None);
        } else {
            next = Some(day);
        }
    }
    let Some(weights) = super::weight_snapshot(pool, user, None, writer.is_some())
        .await
        .map_err(failed)?
    else {
        return Ok(None);
    };
    let mut trend = trend_series(weights.clone());
    let reference = trend.last_key_value().map_or(70.0, |(_, &kg)| kg);
    for kg in trend.values_mut() {
        *kg = rounded(*kg);
    }
    let mut body = json!({
        "profile": setup.as_ref().map(|s| s.present(mobile)),
        "goal": active.map(|g| g.present(mobile)),
        "checkIn": null, "nextCheckInOn": next,
        "goalProgress": null, "pastGoals": []
    });
    let coached = schedule
        .program
        .as_ref()
        .is_some_and(|p| p["mode"] == "coached");
    let mut coaching = None;
    if let Some(setup) = &setup
        && (!mobile || (coached && active.is_some()))
    {
        let profile = &setup.profile;
        let open = match profile.zone.as_deref() {
            _ if refresh_only => today,
            Some(zone) => day_for(pool, user, Some(zone)).await?.0,
            None => today.max((Utc::now() - TimeDelta::hours(12)).date_naive()),
        };
        let food = intake(pool, user, today, open, profile.min_valid_day_kcal)
            .await
            .map_err(failed)?;
        let first = weights.first_key_value().map_or(70.0, |(_, &kg)| kg);
        let Some(result) = estimate(
            profile,
            today,
            open,
            from.unwrap_or(today),
            weights.clone(),
            food,
        ) else {
            return Ok(None);
        };
        if let Some((writer, scheduled)) = pending {
            let proposal = super::coaching::Proposal {
                scheduled,
                today,
                estimate: &result,
                reference: (!trend.is_empty()).then_some(reference),
                goal: &body["goal"],
                program: schedule.program.as_ref().unwrap(),
                sex: &profile.sex,
            };
            body["checkIn"] = proposal.refresh(writer, user).await.map_err(failed)?;
            if body["checkIn"].is_null() {
                return Ok(None);
            }
        }
        if refresh_only {
            return Ok(Some(body));
        }
        let current = result.current;
        if coached {
            let minimum = if profile.sex == "male" {
                1500.0
            } else {
                1200.0
            };
            coaching = Some((current.expenditure_kcal, reference, minimum));
        }
        if let Some(from) = from {
            let Some(decisions) = history(pool, user, writer.is_some())
                .await
                .map_err(failed)?
            else {
                return Ok(None);
            };
            body["history"] = json!(decisions);
            body["referenceWeightKg"] = json!(rounded(reference));
            body["weights"] = Value::Array(weights.range(from..).map(|(day, kg)| {
                json!({"date": day, "weightKg": rounded(*kg), "trendKg": trend[day]})
            }).collect());
            let points: Vec<_> = result.points.into_iter().map(|p| json!({
                "date": p.date, "intakeKcal": p.intake_kcal, "included": p.intake_kcal.is_some(),
                "expenditureKcal": p.expenditure_kcal, "trendKg": p.trend_weight_kg
            })).collect();
            body["expenditure"] = json!({
                "caloriesKcal": current.expenditure_kcal, "staticPriorKcal": profile.prior(today, first),
                "confidence": current.confidence, "loggedDaysLast7": current.logged_days,
                "weighInsLast14": current.weigh_in_days, "points": points
            });
        }
    } else if !mobile {
        body["expenditure"] = Value::Null;
        body["referenceWeightKg"] = json!(reference);
        body["weights"] = json!([]);
        body["history"] = json!([]);
    }
    if mobile {
        let cm = match &setup {
            Some(s) => Some(s.profile.height_cm),
            None => match height(pool, user).await.map_err(failed)? {
                (_, true) => return Ok(None),
                (cm, false) => cm,
            },
        };
        body["program"] = json!(schedule.mobile_program());
        body["suggested"] = json!({
            "heightCm": cm, "weightKg": weights.last_key_value().map(|(_, kg)| rounded(*kg))
        });
    } else {
        body["program"] = schedule.program.unwrap_or(Value::Null);
        body["weightUnit"] = json!(schedule.unit);
    }
    let runs = runs(goals, &trend);
    if let Some(goal) = runs.iter().find(|g| g.end.is_none()) {
        body["goalProgress"] = goal.progress(&trend, today, mobile, coaching);
    }
    body["pastGoals"] = Value::Array(
        runs.iter()
            .rev()
            .filter_map(|g| g.end.map(|end| g.past(end, &trend, mobile)))
            .take(20)
            .collect(),
    );
    Ok(Some(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_can_end_after_the_scheduled_weekday() {
        let monday = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let mut timing = Schedule {
            unit: "kg".into(),
            program: None,
            wait_start: Some(monday + Days::new(2)),
            last_scheduled: None,
            pending: false,
            tied: false,
        };
        assert_eq!(timing.next(monday, 1), monday + Days::new(9));
        timing.wait_start = None;
        assert_eq!(timing.next(monday, 1), monday);
        timing.last_scheduled = Some(monday);
        assert_eq!(timing.next(monday + Days::new(3), 1), monday + Days::new(7));
    }

    #[test]
    fn start_weights_prefer_a_nearby_earlier_day() {
        let day = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let series = Series::from([(day - Days::new(14), 75.0), (day + Days::new(2), 73.0)]);
        assert_eq!(start_point(&series, day).unwrap().1, 75.0);
        assert_eq!(start_point(&series, day + Days::new(1)).unwrap().1, 73.0);
        assert!(start_point(&series, day + Days::new(17)).is_none());
    }
}
