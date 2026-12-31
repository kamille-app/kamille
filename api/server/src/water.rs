//! A signed-in person's fluid for one local day. The mobile water routes
//! are mutations, and remain on the existing writer.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use chrono::NaiveDate;
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/nutrition/water", get(day))
}

// Match calendarParam: take the first value and require a real, zero-padded
// date. Date.UTC interprets years 00–99 as 1900–1999, so they fail its check.
pub(crate) fn calendar_date(params: &[(String, String)]) -> Option<NaiveDate> {
    let (_, raw) = params.iter().find(|(key, _)| key == "date")?;
    if raw.len() != 10 || raw.starts_with("00") {
        return None;
    }
    let date = raw.parse::<NaiveDate>().ok()?;
    (date.to_string() == *raw).then_some(date)
}

#[derive(Serialize)]
struct Day {
    fluid: Fluid,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Fluid {
    unit: String,
    goal_ml: f64,
    water_ml: f64,
    drinks_ml: f64,
    total_ml: f64,
    water: Value,
}

async fn day(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Day>, ApiError> {
    let date = calendar_date(&params).ok_or(ApiError::Web(
        StatusCode::BAD_REQUEST,
        "date must be YYYY-MM-DD",
    ))?;

    // Both inputs store tenths of a millilitre. Aggregate them separately
    // using exact decimals before converting the totals for the web client.
    let fluid = sqlx::query_as::<_, Fluid>(
        "WITH water AS (
             SELECT coalesce(sum(volume_ml), 0) AS ml,
                    coalesce(jsonb_agg(
                        jsonb_build_object('id', id, 'loggedHour', logged_hour,
                                           'loggedMinute', logged_minute, 'volumeMl', volume_ml)
                        ORDER BY logged_hour, logged_minute, created_at
                    ), '[]'::jsonb) AS logs
               FROM nutrition_water_logs
              WHERE user_id = $1 AND local_date = $2 AND deleted_at IS NULL
         ), drinks AS (
             SELECT coalesce(sum(volume_ml), 0) AS ml
               FROM nutrition_log_entries
              WHERE user_id = $1 AND local_date = $2 AND deleted_at IS NULL
                AND volume_ml IS NOT NULL
         ), prefs AS (
             SELECT fitness_weight_unit, preferences #> '{nutrition,fluidGoalMl}' AS goal
               FROM user_preferences WHERE user_id = $1
         )
         SELECT CASE WHEN fitness_weight_unit = 'lbs' THEN 'fl_oz' ELSE 'ml' END AS unit,
                CASE WHEN jsonb_typeof(goal) = 'number'
                          AND goal BETWEEN '500'::jsonb AND '8000'::jsonb
                     THEN goal::float8 ELSE 2500 END AS goal_ml,
                water.ml::float8 AS water_ml, drinks.ml::float8 AS drinks_ml,
                (water.ml + drinks.ml)::float8 AS total_ml, water.logs AS water
           FROM water CROSS JOIN drinks LEFT JOIN prefs ON true",
    )
    .bind(&user.id)
    .bind(date)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(|error| ApiError::database(error, "Failed to load fluid"))?;
    Ok(Json(Day { fluid }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_dates_use_the_first_parameter_and_match_js_years() {
        assert_eq!(calendar_date(&[]), None);
        let parse = |date: &str| {
            calendar_date(&[
                ("date".into(), date.into()),
                ("date".into(), "2000-01-01".into()),
            ])
        };
        for raw in ["0100-01-01", "2000-02-29", "9999-12-31"] {
            assert_eq!(parse(raw).unwrap().to_string(), raw);
        }
        for raw in [
            "",
            "0099-01-01",
            "1900-02-29",
            "2026-2-03",
            "2026- 1-01",
            "2026-12-31T00:00:00Z",
        ] {
            assert_eq!(parse(raw), None);
        }
    }
}
