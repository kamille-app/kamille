//! Owner-only mobile expenditure. As in nutrition/expenditure.ts, the chart
//! range limits the response, never the history used to update the estimate.

#[path = "nutrition_coaching.rs"]
pub(crate) mod coaching;
#[path = "plan_reads.rs"]
pub(crate) mod plan_reads;

use std::collections::BTreeMap;

use axum::{
    Extension, Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{Datelike, Days, NaiveDate, TimeDelta, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{FromRow, PgPool};

use crate::{
    ApiError, User,
    database::PREPARE,
    day_for, mobile_day,
    pagination::{invalid, param},
};
use kamille_platform::zones;

#[derive(FromRow)]
struct Profile {
    sex: String,
    birth_year: i32,
    height_cm: f64,
    activity_level: String,
    initial_expenditure_kcal: Option<i32>,
    min_valid_day_kcal: i32,
}

impl Profile {
    fn prior(&self, today: NaiveDate, kg: f64) -> Option<f64> {
        if let Some(initial) = self.initial_expenditure_kcal.filter(|n| *n > 0) {
            return Some(f64::from(initial));
        }
        let multiplier = match self.activity_level.as_str() {
            "sedentary" => 1.2,
            "light" => 1.375,
            "moderate" => 1.55,
            "active" => 1.725,
            "very_active" => 1.9,
            _ => return None,
        };
        let age = f64::from((today.year() - self.birth_year).clamp(15, 90));
        let base = |kg: f64| {
            10.0 * kg + 6.25 * self.height_cm - 5.0 * age
                + if self.sex == "male" { 5.0 } else { -161.0 }
        };
        // Nobody burns less than nothing. Such a weight counts as little as none.
        let base = Some(base(kg))
            .filter(|kcal| *kcal >= 0.0)
            .unwrap_or_else(|| base(WITHOUT_WEIGHT));
        Some((base * multiplier).round())
    }
}

type Series = BTreeMap<NaiveDate, f64>;

/// What somebody without a weigh-in is taken to weigh.
const WITHOUT_WEIGHT: f64 = 70.0;

// Match String.trim() on measurement names, including the BOM.
const JS_SPACE: &str = "\t\n\u{b}\u{c}\r \u{a0}\u{1680}\u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\u{2007}\u{2008}\u{2009}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";

pub(crate) async fn weight_snapshot(
    pool: &PgPool,
    user: &str,
    incoming: Option<(NaiveDate, i32)>,
) -> Result<Series, sqlx::Error> {
    // A deleted Kamille weight still cuts off later imports. Rank the
    // remaining weights per UTC day at JS Date precision. The lowest of a tie counts.
    // A weigh-in from before 1900 is a slip, and the calculation goes day by day from the
    // first one. So it only stays in the list of measurements.
    let rows = sqlx::query_as::<_, (NaiveDate, f64)>(
        r#"WITH signals AS (
               SELECT date_trunc('milliseconds', e.recorded_at) AS recorded,
                      date_trunc('milliseconds', e.created_at) AS created,
                      coalesce(e.origin = 'kamille', e.provider_slug IS NULL) AS manual,
                      e.origin, e.deleted_at, m.name, m.value
                 FROM fitness_progress_entries e
                 JOIN fitness_progress_measurements m ON m.entry_id = e.id
                WHERE e.user_id = $1 AND m.kind = 'weight'
                UNION ALL
                SELECT $3::date+time '12:00', 'infinity'::timestamp, true, 'kamille', null::timestamp,
                       'Weight', $4::integer::numeric/100 WHERE $4 IS NOT NULL
           ), cutoff AS (
               SELECT min(recorded) AS first_at FROM signals WHERE origin = 'kamille'
           ), ranked AS (
               SELECT recorded::date AS day, value,
                      rank() OVER (PARTITION BY recorded::date ORDER BY manual DESC,
                                   CASE WHEN manual THEN created ELSE recorded END DESC) AS priority
                 FROM signals CROSS JOIN cutoff
                WHERE deleted_at IS NULL AND lower(btrim(name, $2) COLLATE "C") = 'weight'
                  AND value > 0 AND value <> 'NaN'::numeric AND recorded >= '1900-01-01'
                  AND (first_at IS NULL OR origin IS NULL OR origin NOT IN ('whoop','hevy')
                       OR recorded <= first_at)
           )
           SELECT day, min(value)::float8
             FROM ranked WHERE priority = 1 GROUP BY day"#,
    )
    .bind(user)
    .bind(JS_SPACE)
    .bind(incoming.map(|i|i.0))
    .bind(incoming.map(|i|i.1))
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

async fn intake(
    pool: &PgPool,
    user: &str,
    today: NaiveDate,
    open_from: NaiveDate,
    minimum: i32,
) -> Result<Series, sqlx::Error> {
    // A fast counts immediately, even without entries. Otherwise count
    // only finished normal days with enough non-deleted food logged.
    let rows = sqlx::query_as::<_, (NaiveDate, f64)>(
        "SELECT local_date, 0::float8 FROM nutrition_days
          WHERE user_id = $1 AND status = 'fasting' AND local_date <= $2
          UNION ALL
         SELECT e.local_date, coalesce(nullif(sum(e.calories_kcal), 'NaN'::numeric), 0)::float8
           FROM nutrition_log_entries e
           LEFT JOIN nutrition_days d ON d.user_id = e.user_id AND d.local_date = e.local_date
          WHERE e.user_id = $1 AND e.deleted_at IS NULL AND e.local_date <= $2
            AND e.local_date < $3 AND coalesce(d.status, 'normal') = 'normal'
          GROUP BY e.local_date
         HAVING coalesce(nullif(sum(e.calories_kcal), 'NaN'::numeric), 0) >= $4::int",
    )
    .bind(user)
    .bind(today)
    .bind(open_from)
    .bind(minimum)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

fn trend_series(mut weights: Series) -> Series {
    // Gap-aware exponential average. Keep full precision for the slope.
    let mut previous: Option<(NaiveDate, f64)> = None;
    for (&day, kg) in &mut weights {
        if let Some((last, trend)) = previous {
            let elapsed = (day - last).num_days() as f64;
            let alpha = 1.0 - (-elapsed / 10.0).exp();
            *kg = alpha * *kg + (1.0 - alpha) * trend;
        }
        previous = Some((day, *kg));
    }
    weights
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Point {
    date: NaiveDate,
    expenditure_kcal: f64,
    intake_kcal: Option<f64>,
    trend_weight_kg: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Current {
    expenditure_kcal: f64,
    confidence: &'static str,
    logged_days: usize,
    weigh_in_days: usize,
}

#[derive(Serialize)]
struct Estimate {
    current: Current,
    points: Vec<Point>,
}

fn estimate(
    profile: &Profile,
    today: NaiveDate,
    open_from: NaiveDate,
    from: NaiveDate,
    weights: Series,
    intake: Series,
) -> Option<Estimate> {
    let trend = trend_series(weights);
    // Even a first weigh-in after the requested day sets the static prior.
    let kg = trend
        .first_key_value()
        .map_or(WITHOUT_WEIGHT, |(_, &kg)| kg);
    let mut kcal = profile.prior(today, kg)?;
    let mut current = Current {
        expenditure_kcal: kcal,
        confidence: "calibrating",
        logged_days: 0,
        weigh_in_days: 0,
    };
    let mut points = Vec::new();
    let trend_on = |day| trend.range(..=day).next_back().map(|(_, &v)| v);
    let first = trend.keys().take(1).chain(intake.keys().take(1)).min();
    let Some(&first) = first else {
        return Some(Estimate { current, points });
    };
    // Leave out-of-contract dates to Bun instead of iterating an
    // unbounded number of calendar days from a malformed import.
    if first.year() < 1900 {
        return None;
    }
    for offset in 0..=(today - first).num_days() {
        let date = first + TimeDelta::days(offset);
        let food = intake.get(&date).copied();
        // On an open day the food window ends yesterday in the account
        // zone. Weights still run through the chart date.
        let end = if date >= open_from && food.is_none() {
            open_from - Days::new(1)
        } else {
            date
        };
        let start = end - Days::new(6);
        let week = intake.range(start..=end);
        current.logged_days = week.clone().count();
        current.weigh_in_days = trend.range(date - Days::new(13)..=date).count();
        let weight = trend_on(date);
        current.confidence = if offset < 14 {
            "calibrating"
        } else if current.logged_days < 5 || current.weigh_in_days < 2 {
            "holding"
        } else {
            // The adherence thresholds may be met even when both
            // weigh-ins are too recent to estimate the week's slope.
            if let (Some(before), Some(after)) = (trend_on(start), weight) {
                let mean = week.map(|(_, v)| v).sum::<f64>() / current.logged_days as f64;
                let span = (date - start).num_days() as f64;
                let slope = ((after - before) / span).clamp(-0.15, 0.15);
                let implied = mean - slope * 7700.0;
                let target = implied
                    .max((kcal * 0.75).max(1000.0))
                    .min((kcal * 1.35).min(8000.0));
                kcal += 0.2 * (target - kcal);
            }
            "updating"
        };
        current.expenditure_kcal = kcal.round();
        if date >= from {
            points.push(Point {
                date,
                expenditure_kcal: current.expenditure_kcal,
                intake_kcal: food,
                trend_weight_kg: weight.map(|v| (v * 100.0).round() / 100.0),
            });
        }
    }
    Some(Estimate { current, points })
}

pub(crate) async fn expenditure(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, Response> {
    let requested = param(&params, "timeZone");
    let (today, zone) = mobile_day(&pool, &user.id, requested).await?;
    let from = match param(&params, "from") {
        None => today - Days::new(29),
        Some(raw) => {
            let Some(day) = raw.parse::<NaiveDate>().ok().filter(|day| {
                ("1900-01-01"..="2100-12-31").contains(&raw) && day.to_string() == raw
            }) else {
                return Ok(invalid(vec![json!({
                    "path": "from",
                    "message": "from must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31"
                })]));
            };
            day
        }
    };
    let failed = |e| ApiError::mobile(e).into_response();
    let profile = sqlx::query_as::<_, Profile>(
        "SELECT p.sex, p.birth_year, coalesce(nullif(p.height_cm,'NaN'::numeric),0)::float8 AS height_cm,
                p.activity_level, p.initial_expenditure_kcal, p.min_valid_day_kcal
           FROM nutrition_profiles p
          WHERE p.user_id = $1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(failed)?;
    let Some(profile) = profile else {
        return Ok(Json(json!({"current": null, "points": []})).into_response());
    };
    let saved = zones::stored_zone(&pool, &user.id).await.map_err(failed)?;
    let open_from = match saved.as_deref() {
        Some(saved) if saved == zone => today,
        Some(saved) => day_for(&pool, &user.id, Some(saved)).await?.0,
        None => today.max((Utc::now() - TimeDelta::hours(12)).date_naive()),
    };
    let weights = weight_snapshot(&pool, &user.id, None)
        .await
        .map_err(failed)?;
    let intake = intake(
        &pool,
        &user.id,
        today,
        open_from,
        profile.min_valid_day_kcal,
    )
    .await
    .map_err(failed)?;
    let Some(result) = estimate(&profile, today, open_from, from, weights, intake) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(Json(result).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(offset: u64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() + Days::new(offset)
    }

    fn profile() -> Profile {
        Profile {
            sex: "male".into(),
            birth_year: 1990,
            height_cm: 180.0,
            activity_level: "moderate".into(),
            initial_expenditure_kcal: None,
            min_valid_day_kcal: 500,
        }
    }

    #[test]
    fn matches_compute_expenditure_across_calibration_and_gaps() {
        let weights = Series::from([
            (day(0), 80.0),
            (day(5), 80.4),
            (day(10), 79.2),
            (day(15), 78.25),
            (day(20), 77.9),
            (day(21), 77.75),
        ]);
        let mut food: Series = (0..21)
            .map(|i| (day(i), 2025.25 + i as f64 * 5.0))
            .collect();
        food.remove(&day(16)); // incomplete
        food.insert(day(18), 0.0); // fasting
        let result = estimate(&profile(), day(21), day(21), day(13), weights, food).unwrap();
        // From the Bun model. The last update uses today's weight but
        // yesterday's food window, including one fast and one missing day.
        assert_eq!(
            result
                .points
                .iter()
                .map(|p| p.expenditure_kcal as i32)
                .collect::<Vec<_>>(),
            [2713, 2683, 2795, 2808, 2820, 2760, 2713, 2753, 2785]
        );
        assert_eq!(result.current.confidence, "updating");
        assert_eq!(result.current.logged_days, 6);
        assert_eq!(result.current.weigh_in_days, 4);
        assert_eq!(result.points[8].trend_weight_kg, Some(78.59));
        assert_eq!(result.points[8].intake_kcal, None);
    }

    #[test]
    fn a_start_below_zero_is_that_of_somebody_without_a_weigh_in() {
        let small = Profile {
            sex: "female".into(),
            birth_year: 1900,
            height_cm: 50.0,
            ..profile()
        };
        let without = small.prior(day(0), WITHOUT_WEIGHT);
        // 10 * 70 + 6.25 * 50 - 5 * 90 - 161, times 1.55.
        assert_eq!(without, Some(622.0));
        assert_eq!(small.prior(day(0), 5.0), without);
        // The first weight that is not below zero counts as it is.
        assert_eq!(small.prior(day(0), 29.85), Some(0.0));
        assert_eq!(small.prior(day(0), 40.0), Some(157.0));
    }

    #[test]
    fn recent_weigh_ins_without_a_starting_trend_keep_the_prior() {
        let weights = Series::from([(day(13), 80.0), (day(14), 79.0)]);
        let food = (0..14).map(|i| (day(i), 2100.0)).collect();
        let result = estimate(&profile(), day(14), day(14), day(0), weights, food).unwrap();
        assert_eq!(result.current.confidence, "updating");
        assert_eq!(result.current.expenditure_kcal, 2713.0);
        assert_eq!(result.points[12].trend_weight_kg, None);
        assert_eq!(result.points[13].trend_weight_kg, Some(80.0));
    }

    #[test]
    fn holds_after_logging_stops_even_when_chart_starts_in_the_future() {
        let mut profile = profile();
        profile.initial_expenditure_kcal = Some(2500);
        let weights = Series::from([(day(0), 80.0), (day(7), 80.0), (day(14), 80.0)]);
        let food = (0..15).map(|i| (day(i), 2000.0)).collect();
        let result = estimate(&profile, day(21), day(21), day(22), weights, food).unwrap();
        assert!(result.points.is_empty());
        assert_eq!(result.current.confidence, "holding");
        assert_eq!(result.current.expenditure_kcal, 2256.0);
        assert_eq!(result.current.logged_days, 1);
        assert_eq!(result.current.weigh_in_days, 1);
    }
}
