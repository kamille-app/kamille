//! A signed-in person's fluid for one local day. The mobile water routes
//! are mutations, and remain on the existing writer.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User, calendar_date};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/nutrition/water", get(day))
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
