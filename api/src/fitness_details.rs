//! Owner-only routine details for the website and token clients.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::Value;
use sqlx::PgPool;

use crate::{ApiError, User, mobile::not_found, nutrition::js_trim, parse_uuid};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/fitness/routines/{id}", get(routine))
        .route("/api/fitness/page-data/routine", get(routine_page))
}

const MISSING: &str = "Routine not found.";

pub(crate) fn set_kind(raw: Option<&str>) -> &'static str {
    match js_trim(raw.unwrap_or_default())
        .to_ascii_lowercase()
        .as_str()
    {
        "warmup" => "warmup",
        "dropset" => "dropset",
        "failure" => "failure",
        _ => "working",
    }
}

pub(crate) async fn routine(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(&raw) else {
        return Ok(not_found(MISSING));
    };

    let row = load_routine(&pool, &user.id, id, false)
        .await
        .map_err(ApiError::mobile)?;
    let Some(mut body) = row else {
        return Ok(not_found(MISSING));
    };
    for exercise in body["exercises"].as_array_mut().into_iter().flatten() {
        for set in exercise["sets"].as_array_mut().into_iter().flatten() {
            set["kind"] = Value::from(set_kind(set["kind"].as_str()));
        }
    }
    Ok(Json(body).into_response())
}

pub(crate) async fn routine_page(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    let missing = || ApiError::not_found("Routine not found");
    let id = crate::pagination::param(&params, "id")
        .and_then(parse_uuid)
        .ok_or_else(missing)?;
    load_routine(&pool, &user.id, id, true)
        .await
        .map_err(|error| ApiError::database(error, "Failed to get routine"))?
        .map(Json)
        .ok_or_else(missing)
}

// Share owner scoping, order and link resolution. Web needs the editor's raw
// set kind, decimal strings and independent range bounds, unlike mobile.
async fn load_routine(
    pool: &PgPool,
    user_id: &str,
    id: uuid::Uuid,
    web: bool,
) -> Result<Option<Value>, sqlx::Error> {
    // Keep the stored item name even if the link is missing or belongs to a
    // different account. Only the scoped exercise can supply its id and type.
    // Both numeric set fields are stored at scale 2, including kilogram weights.
    sqlx::query_scalar::<_, Value>(
        r#"SELECT jsonb_build_object(
                 'id', r.id, 'name', r.name, 'notes', r.notes,
                 'exercises', items.exercises
             ) || CASE WHEN $3::boolean THEN jsonb_build_object(
                 'providerSlug', r.provider_slug, 'readOnly', r.provider_slug IS NOT NULL
             ) ELSE jsonb_build_object(
                 'source', coalesce(r.provider_slug, 'manual'), 'folderName', f.title,
                 'updatedAt', to_char(r.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                 'exerciseCount', items.total
             ) END
             FROM fitness_routines r
             LEFT JOIN fitness_routine_folders f
               ON NOT $3 AND f.user_id = r.user_id AND f.provider_slug = 'hevy'
              AND f.external_id = coalesce(r.folder_external_id, '') AND f.deleted_at IS NULL
             CROSS JOIN LATERAL (
               SELECT count(*) AS total,
                      coalesce(jsonb_agg(jsonb_build_object(
                        'exerciseId', e.id, 'name', i.exercise_name,
                        'trackingType', e.tracking_type, 'notes', i.notes,
                        'restSeconds', i.rest_seconds,
                        CASE WHEN $3 THEN 'supersetId' ELSE 'supersetGroup' END, i.superset_id,
                        'sets', coalesce((
                          SELECT jsonb_agg(CASE WHEN $3 THEN jsonb_build_object(
                            'setType', s.set_type, 'weightKg', s.weight_kg::text, 'reps', s.reps,
                            'repRangeStart', s.rep_range_start, 'repRangeEnd', s.rep_range_end,
                            'durationSec', s.duration_sec, 'distanceM', s.distance_m
                          ) ELSE jsonb_build_object(
                            'kind', s.set_type, 'weightKg', s.weight_kg, 'reps', s.reps,
                            'repRange', CASE WHEN s.rep_range_start IS NOT NULL
                                                  AND s.rep_range_end IS NOT NULL
                                        THEN jsonb_build_object('min', s.rep_range_start,
                                                                'max', s.rep_range_end) END,
                            'durationSeconds', s.duration_sec, 'distanceMeters', s.distance_m,
                            'customMetric', s.custom_metric
                          ) END ORDER BY s.order_index)
                          FROM fitness_routine_sets s WHERE s.item_id = i.id
                        ), '[]'::jsonb)
                      ) ORDER BY i.day_index, i.order_index), '[]'::jsonb) AS exercises
                 FROM fitness_routine_items i
                 LEFT JOIN exercises e ON e.id = i.exercise_id
                  AND (e.user_id IS NULL OR e.user_id = r.user_id)
                WHERE i.routine_id = r.id
             ) items
            WHERE r.id = $1 AND r.user_id = $2 AND r.deleted_at IS NULL"#,
    )
    .bind(id)
    .bind(user_id)
    .bind(web)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_kinds_default_to_working_and_trim_as_in_bun() {
        for kind in [None, Some("normal"), Some("unknown"), Some("")] {
            assert_eq!(set_kind(kind), "working");
        }
        assert_eq!(set_kind(Some("\u{feff} WaRmUp\t")), "warmup");
        assert_eq!(set_kind(Some("DROPSET")), "dropset");
        assert_eq!(set_kind(Some("failure")), "failure");
    }
}
