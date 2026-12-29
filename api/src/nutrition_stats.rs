//! The web food diary shows all logged calories. The mobile charts omit
//! incomplete days and average daily totals, never individual meals.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::Response,
    routing::get,
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User, media_stats::Range, pagination::param};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/week", get(week))
        .route("/api/v1/nutrition/statistics", get(statistics))
}

// The web calendar uses four-digit years, including the cursor one day
// beyond the last day of the week.
fn week_start(params: &[(String, String)]) -> Option<NaiveDate> {
    let raw = param(params, "start")?;
    let day = raw.parse::<NaiveDate>().ok()?;
    (("1000-01-01"..="9999-12-24").contains(&raw) && day.to_string() == raw).then_some(day)
}

pub(crate) async fn week(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    let start = week_start(&params).ok_or(ApiError::Web(
        StatusCode::BAD_REQUEST,
        "start must be YYYY-MM-DD",
    ))?;

    // planInForce uses the last plan in effect on the day, or the earliest
    // plan when the diary predates the user's first goal. Keep historical
    // plans even when they are no longer active.
    let days = sqlx::query_scalar::<_, Value>(
        "WITH dates AS (
             SELECT $2::date + n AS day FROM generate_series(0, 6) AS n
         ), logged AS (
             SELECT local_date, sum(calories_kcal) AS calories
               FROM nutrition_log_entries
              WHERE user_id = $1 AND deleted_at IS NULL
                AND local_date BETWEEN $2 AND $2::date + 6
              GROUP BY local_date
         ), plans AS (
             SELECT effective_from, created_at,
                    jsonb_build_object('caloriesKcal', target_calories_kcal,
                                       'proteinG', target_protein_g,
                                       'carbsG', target_carbs_g,
                                       'fatG', target_fat_g,
                                       'fiberG', target_fiber_g) AS targets
               FROM nutrition_programs WHERE user_id = $1
         )
         SELECT jsonb_build_object('date', day, 'caloriesKcal', coalesce(calories, 0),
                    'targets', coalesce(
                        (SELECT targets FROM plans WHERE effective_from <= day
                         ORDER BY effective_from DESC, created_at DESC LIMIT 1),
                        (SELECT targets FROM plans ORDER BY effective_from, created_at LIMIT 1)
                    ))
           FROM dates LEFT JOIN logged ON local_date = day
          ORDER BY day",
    )
    .bind(&user.id)
    .bind(start)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load nutrition week"))?;

    Ok(Json(json!({"start": start, "days": days})))
}

#[derive(FromRow)]
struct Daily {
    date: NaiveDate,
    calories: f64,
    protein: f64,
    carbs: f64,
    fat: f64,
}

#[derive(Default)]
struct Totals {
    days: usize,
    calories: f64,
    protein: f64,
    carbs: f64,
    fat: f64,
}

impl Totals {
    fn add(&mut self, day: &Daily) {
        self.days += 1;
        self.calories += day.calories;
        self.protein += day.protein;
        self.carbs += day.carbs;
        self.fat += day.fat;
    }

    fn mean(&self, value: f64) -> Option<f64> {
        (self.days > 0).then(|| (value / self.days as f64 * 100.0).round() / 100.0)
    }
}

pub(crate) async fn statistics(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let range = match Range::read(&pool, &user.id, &params).await {
        Ok(range) => range,
        Err(response) => return Ok(response),
    };

    // Sum numeric columns before casting and accumulate in date order to
    // reproduce the two-decimal averages of area-series.ts.
    let rows = sqlx::query_as::<_, Daily>(
        "SELECT e.local_date AS date, sum(e.calories_kcal)::float8 AS calories,
                sum(e.protein_g)::float8 AS protein, sum(e.carbs_g)::float8 AS carbs,
                sum(e.fat_g)::float8 AS fat
           FROM nutrition_log_entries e
           LEFT JOIN nutrition_days d ON d.user_id = e.user_id AND d.local_date = e.local_date
          WHERE e.user_id = $1 AND e.deleted_at IS NULL
            AND e.local_date BETWEEN $2 AND $3 AND d.status IS DISTINCT FROM 'incomplete'
          GROUP BY e.local_date ORDER BY e.local_date",
    )
    .bind(&user.id)
    .bind(range.start())
    .bind(range.to)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;

    let mut buckets = BTreeMap::<NaiveDate, Totals>::new();
    let mut total = Totals::default();
    for day in rows {
        total.add(&day);
        buckets.entry(range.align(day.date)).or_default().add(&day);
    }
    let series = range
        .dates(&buckets)
        .into_iter()
        .map(|date| {
            let bucket = buckets.remove(&date).unwrap_or_default();
            json!({
                "date": date,
                "loggedDayCount": bucket.days,
                "averageCaloriesKcal": bucket.mean(bucket.calories),
                "averageProteinGrams": bucket.mean(bucket.protein),
            })
        })
        .collect();

    Ok(range.response(
        json!({
            "loggedDayCount": total.days,
            "averageCaloriesKcal": total.mean(total.calories),
            "averageProteinGrams": total.mean(total.protein),
            "averageCarbsGrams": total.mean(total.carbs),
            "averageFatGrams": total.mean(total.fat),
        }),
        series,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn week_accepts_a_real_day_and_uses_the_first_start() {
        assert_eq!(week_start(&[]), None);
        let parse = |raw: &str| {
            week_start(&[
                ("start".into(), raw.into()),
                ("start".into(), "2025-01-01".into()),
            ])
        };
        for raw in ["", "2026-02-29", "2026-1-01", "0100-01-01", "9999-12-25"] {
            assert_eq!(parse(raw), None);
        }
        assert_eq!(parse("2024-02-29"), NaiveDate::from_ymd_opt(2024, 2, 29));
    }

    #[test]
    fn averages_distinguish_empty_buckets_from_zero_calorie_days() {
        let mut total = Totals::default();
        assert_eq!(total.mean(total.calories), None);
        for calories in [0.0, 100.25, 100.25] {
            total.add(&Daily {
                date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                calories,
                protein: 0.0,
                carbs: 0.0,
                fat: 0.0,
            });
        }
        assert_eq!(total.mean(total.calories), Some(66.83));
        assert_eq!(total.mean(total.protein), Some(0.0));
    }
}
