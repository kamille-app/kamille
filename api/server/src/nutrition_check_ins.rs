//! The weekly check-ins of the plan: those decided, for the app, and a single one.
use axum::{
    Extension, Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    nutrition_macros::Macros,
    pagination::{cursor_issue, decode_text_cursor, encode_cursor, invalid, limit, param},
    parse_uuid,
};

const CHECK_INS: &str = "nutrition-check-ins";

#[derive(FromRow)]
struct CheckIn {
    id: Uuid,
    date: NaiveDate,
    status: String,
    logged_days: i32,
    weigh_in_days: i32,
    previous_expenditure_kcal: f64,
    expenditure_kcal: f64,
    trend_weight_kg: Option<f64>,
    previous_targets: Value,
    proposed_targets: Value,
    applied_targets: Option<Value>,
    decided_at: Option<String>,
}

impl CheckIn {
    fn present(self) -> Value {
        let current = Macros::targets(self.previous_targets);
        let proposed = Macros::targets(self.proposed_targets);
        let keep = current
            .as_ref()
            .zip(proposed.as_ref())
            .is_some_and(|(a, b)| a.same_targets(b));
        json!({
            "id": self.id, "date": self.date, "status": self.status,
            "loggedDays": self.logged_days, "weighInDays": self.weigh_in_days,
            "previousExpenditureKcal": self.previous_expenditure_kcal,
            "expenditureKcal": self.expenditure_kcal, "trendWeightKg": self.trend_weight_kg,
            "currentTargets": current, "proposedTargets": proposed,
            "appliedTargets": self.applied_targets.and_then(Macros::targets),
            "keepRecommended": keep, "decidedAt": self.decided_at,
        })
    }
}

/// A check-in as the website names it, in the words of the app.
pub(crate) fn app_check_in(row: &Value) -> Option<Value> {
    let text = |name: &str| row[name].as_str().map(str::to_owned);
    let count = |name: &str| row[name].as_i64()?.try_into().ok();
    let row = CheckIn {
        id: parse_uuid(row["id"].as_str()?)?,
        date: row["scheduledFor"].as_str()?.parse().ok()?,
        status: text("status")?,
        logged_days: count("adherenceLoggedDays")?,
        weigh_in_days: count("adherenceWeighInDays")?,
        previous_expenditure_kcal: row["previousExpenditureKcal"].as_f64()?,
        expenditure_kcal: row["newExpenditureKcal"].as_f64()?,
        trend_weight_kg: row["trendWeightKg"].as_f64(),
        previous_targets: row["previousTargets"].clone(),
        proposed_targets: row["proposedTargets"].clone(),
        applied_targets: Some(row["appliedTargets"].clone()),
        decided_at: text("decidedAt"),
    };
    Some(row.present())
}

fn check_in_cursor(raw: &str) -> Option<(NaiveDate, Uuid)> {
    let (day, id) = decode_text_cursor(CHECK_INS, raw)?;
    let date = day.parse::<NaiveDate>().ok()?;
    // Match isCalendarDate, including Date.UTC's treatment of years 00–99.
    (day.len() == 10 && !day.starts_with("00") && date.to_string() == day).then_some((date, id))
}

pub(crate) async fn check_ins(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let limit = limit(&params, &mut issues);
    let cursor = param(&params, "cursor");
    let after = cursor.and_then(check_in_cursor);
    if cursor.is_some() && after.is_none() {
        issues.push(cursor_issue());
    }
    if !issues.is_empty() {
        return Ok(invalid(issues));
    }
    let (date, id) = after.unzip();
    let mut rows = sqlx::query_as::<_, CheckIn>(
        r#"SELECT id, scheduled_for AS date, status, adherence_logged_days AS logged_days,
                  adherence_weigh_in_days AS weigh_in_days, previous_expenditure_kcal::float8,
                  new_expenditure_kcal::float8 AS expenditure_kcal, trend_weight_kg::float8,
                  previous_targets, proposed_targets, applied_targets,
                  to_char(decided_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS decided_at
             FROM nutrition_check_ins
            WHERE user_id = $1 AND status <> 'pending'
              AND ($2::date IS NULL OR (scheduled_for, id) < ($2, $3::uuid))
            ORDER BY scheduled_for DESC, id DESC LIMIT $4"#,
    )
    .bind(&user.id)
    .bind(date)
    .bind(id)
    .bind(limit as i64 + 1)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let next = (rows.len() > limit).then(|| {
        let last = &rows[limit - 1];
        encode_cursor(CHECK_INS, &last.date.to_string(), &last.id.to_string())
    });
    rows.truncate(limit);
    let items: Vec<_> = rows.into_iter().map(CheckIn::present).collect();
    Ok(Json(json!({"items": items, "nextCursor": next})).into_response())
}

async fn decision(pool: &PgPool, user: &str, id: Uuid, pending: bool) -> Result<CheckIn, ApiError> {
    let row = sqlx::query_as::<_, CheckIn>(
        r#"SELECT id, scheduled_for AS date, status, adherence_logged_days AS logged_days,
              adherence_weigh_in_days AS weigh_in_days, previous_expenditure_kcal::float8,
              new_expenditure_kcal::float8 AS expenditure_kcal, trend_weight_kg::float8,
              previous_targets, proposed_targets, applied_targets,
              to_char(decided_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS decided_at
         FROM nutrition_check_ins WHERE user_id = $1 AND id=$2 AND (status='pending')=$3"#,
    )
    .bind(user)
    .bind(id)
    .bind(pending)
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load check-in"))?;
    Ok(row)
}
pub(crate) async fn app_decision(
    pool: &PgPool,
    user: &str,
    id: Uuid,
    pending: bool,
) -> Result<Value, ApiError> {
    Ok(decision(pool, user, id, pending).await?.present())
}
pub(crate) async fn decided(pool: &PgPool, user: &str, id: Uuid) -> Result<Value, ApiError> {
    let row = decision(pool, user, id, false).await?;
    let targets = |v: Value| Macros::targets(v).map(|m| m.web());
    Ok(json!({
      "id":row.id,"scheduledFor":row.date,"status":row.status,"adherenceLoggedDays":row.logged_days,
      "adherenceWeighInDays":row.weigh_in_days,"previousExpenditureKcal":row.previous_expenditure_kcal,
      "newExpenditureKcal":row.expenditure_kcal,"trendWeightKg":row.trend_weight_kg,
      "previousTargets":targets(row.previous_targets),"proposedTargets":targets(row.proposed_targets),
      "appliedTargets":row.applied_targets.and_then(targets),"decidedAt":row.decided_at,
      "recommendHold":row.status!="accepted"
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_canonical_calendar_positions_resume_check_ins() {
        let id = "23549503-b648-4878-b46e-8a4eec499373";
        assert!(check_in_cursor(&encode_cursor(CHECK_INS, "2024-02-29", id)).is_some());
        for day in [
            "2026-02-29",
            "2026-2-01",
            "0099-01-01",
            "2026-01-01T00:00:00Z",
        ] {
            assert!(check_in_cursor(&encode_cursor(CHECK_INS, day, id)).is_none());
        }
        assert!(check_in_cursor(&encode_cursor("recipes", "2024-02-29", id)).is_none());
    }
}
