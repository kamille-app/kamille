//! The web setup screen only needs the active plan and the latest body
//! measurements. Intake history and expenditure calculations do not appear
//! in this response.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/nutrition/profile", get(profile::<false>))
}

#[derive(FromRow, Serialize)]
struct NutritionProfile {
    profile: Option<Value>,
    goal: Option<Value>,
    program: Option<Value>,
    prefill: Value,
    #[serde(skip)]
    ambiguous: bool,
}

// btrim defaults to plain space. Match String.trim() on measurement names.
const JS_SPACE: &str = "\t\n\u{b}\u{c}\r \u{a0}\u{1680}\u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\u{2007}\u{2008}\u{2009}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";

pub(crate) async fn profile<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // Match bodySignals and dailyWeights. Even a removed Kamille weight
    // cuts off subsequent imports. Legacy null origins affect the same-day
    // ranking without applying that cutoff. JS dates compare milliseconds.
    let result = sqlx::query_as::<_, NutritionProfile>(
        r#"WITH signals AS (
               SELECT date_trunc('milliseconds', e.recorded_at) AS recorded,
                      date_trunc('milliseconds', e.created_at) AS created,
                      e.origin, e.deleted_at, m.kind, m.value,
                      lower(btrim(m.name, $2) COLLATE "C") AS name,
                      coalesce(e.origin = 'kamille', e.provider_slug IS NULL) AS manual
                 FROM fitness_progress_entries e
                 JOIN fitness_progress_measurements m ON m.entry_id = e.id
                WHERE e.user_id = $1 AND m.kind IN ('weight', 'length')
           ), cutoff AS (
               SELECT min(recorded) AS first_at FROM signals
                WHERE origin = 'kamille' AND kind = 'weight'
           ), latest_weight AS (
               SELECT value FROM signals CROSS JOIN cutoff
                WHERE deleted_at IS NULL AND kind = 'weight' AND name = 'weight'
                  AND value > 0 AND value <> 'NaN'::numeric
                  AND (first_at IS NULL OR origin IS NULL OR origin NOT IN ('whoop', 'hevy')
                       OR recorded <= first_at)
                ORDER BY recorded::date DESC, manual DESC,
                         CASE WHEN manual THEN created ELSE recorded END DESC
                FETCH FIRST 1 ROW WITH TIES
           ), latest_height AS (
               SELECT coalesce(nullif(value, 'NaN'::numeric), 0) AS value FROM signals
                WHERE deleted_at IS NULL AND kind = 'length' AND name = 'height'
                  AND recorded >= timestamp '1970-01-01'
                ORDER BY recorded DESC FETCH FIRST 1 ROW WITH TIES
           )
           SELECT CASE WHEN p.user_id IS NOT NULL THEN jsonb_build_object(
                      'sex', p.sex, 'birthYear', p.birth_year,
                      'heightCm', coalesce(nullif(p.height_cm, 'NaN'::numeric), 0),
                      'activityLevel', p.activity_level,
                      'initialExpenditureKcal', p.initial_expenditure_kcal,
                      'checkinDayOfWeek', p.checkin_day_of_week,
                      'minValidDayKcal', p.min_valid_day_kcal,
                      'timelineStartHour', p.timeline_start_hour,
                      'timelineEndHour', p.timeline_end_hour
                  ) END AS profile,
                  CASE WHEN g.id IS NOT NULL THEN jsonb_build_object(
                      'id', g.id, 'goalType', g.goal_type,
                      'ratePctPerWeek', coalesce(nullif(g.target_rate_pct_per_week, 'NaN'::numeric), 0),
                      'targetWeightKg', nullif(g.target_weight_kg, 'NaN'::numeric),
                      'startedOn', g.started_on
                  ) END AS goal,
                  CASE WHEN r.id IS NOT NULL THEN jsonb_build_object(
                      'id', r.id, 'goalId', r.goal_id, 'mode', r.mode,
                      'proteinLevel', r.protein_level, 'macroSplit', r.macro_split,
                      'effectiveFrom', r.effective_from,
                      'targets', jsonb_build_object(
                         'caloriesKcal', r.target_calories_kcal,
                         'proteinG', coalesce(nullif(r.target_protein_g, 'NaN'::numeric), 0),
                         'carbsG', coalesce(nullif(r.target_carbs_g, 'NaN'::numeric), 0),
                         'fatG', coalesce(nullif(r.target_fat_g, 'NaN'::numeric), 0),
                         'fiberG', coalesce(nullif(r.target_fiber_g, 'NaN'::numeric), 0)
                      )
                  ) END AS program,
                  jsonb_build_object(
                      'weightKg', w.kg,
                      'heightCm', CASE WHEN p.user_id IS NULL THEN h.cm
                                       ELSE coalesce(nullif(p.height_cm, 'NaN'::numeric), 0) END,
                      'weightUnit', CASE WHEN u.fitness_weight_unit = 'lbs' THEN 'lbs' ELSE 'kg' END
                  ) AS prefill,
                  (w.conflict OR (p.user_id IS NULL AND h.conflict)) AS ambiguous
             FROM (SELECT min(value) AS kg, min(value) IS DISTINCT FROM max(value) AS conflict
                     FROM latest_weight) w
             CROSS JOIN (SELECT min(value) AS cm, min(value) IS DISTINCT FROM max(value) AS conflict
                           FROM latest_height) h
             LEFT JOIN user_preferences u ON u.user_id = $1
             LEFT JOIN nutrition_profiles p ON p.user_id = $1
             LEFT JOIN nutrition_goals g ON g.user_id = $1 AND g.is_active
             LEFT JOIN nutrition_programs r ON r.user_id = $1 AND r.is_active
               AND EXISTS (SELECT 1 FROM nutrition_goals own
                            WHERE own.id = r.goal_id AND own.user_id = $1)"#,
    )
    .bind(&user.id)
    .bind(JS_SPACE)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(|error| ApiError::database(error, "Failed to load nutrition profile"))?;

    // Bun keeps the last equally ranked row from an unordered scan. Leave
    // conflicting ties to that handler instead of selecting another value.
    // Direct reads use the deterministic minimum from the equally ranked set.
    if !DIRECT && result.ambiguous {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(result).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nutrition::js_trim;

    #[test]
    fn measurement_name_whitespace_matches_the_browser() {
        let spaces: String = (0..=0xffff)
            .filter_map(char::from_u32)
            .filter(|c| js_trim(&c.to_string()).is_empty())
            .collect();
        assert_eq!(JS_SPACE, spaces);
    }
}
