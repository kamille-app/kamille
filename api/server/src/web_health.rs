//! The website lists the owner's latest 30 cycles, including repeated local days.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDateTime;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{ApiError, User, activity_stats::iso, database::PREPARE};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/health/whoop", get(whoop))
}

fn database(error: sqlx::Error) -> ApiError {
    ApiError::database(error, "Failed to load Whoop")
}

async fn whoop(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // This view excludes deleted connections and keeps sync errors in Bun.
    let (status, synced, needs_bun) =
        sqlx::query_as::<_, (Option<String>, Option<NaiveDateTime>, bool)>(
            "SELECT status, last_synced_at, needs_bun
               FROM public.kamille_api_mobile_whoop WHERE user_id = $1",
        )
        .bind(&user.id)
        .persistent(*PREPARE)
        .fetch_optional(&pool)
        .await
        .map_err(database)?
        .unwrap_or_default();
    if needs_bun {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    // Only return the nap count and known workout fields. Preserve missing
    // keys vs explicit nulls. A nested value in a scalar field marks the
    // workout for local handling without sending the payload to Rust.
    let cycles = sqlx::query_scalar::<_, Value>(
        r#"SELECT jsonb_build_object(
             'id', id, 'localDate', local_date,
             'startTime', to_char(start_time,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
             'endTime', to_char(end_time,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
             'timezoneOffset', timezone_offset,
             'strain', nullif(strain,'NaN'), 'strainState', strain_state,
             'kilojoule', nullif(kilojoule,'NaN'), 'avgHr', avg_hr, 'maxHr', max_hr,
             'stepCount', step_count, 'recoveryScore', recovery_score,
             'recoveryState', recovery_state, 'restingHr', resting_hr,
             'hrvRmssd', nullif(hrv_rmssd,'NaN'), 'spo2', nullif(spo2,'NaN'),
             'skinTempC', nullif(skin_temp_c,'NaN'),
             'sleepPerformance', nullif(performance,'NaN'),
             'sleepConsistency', nullif(consistency,'NaN'),
             'sleepEfficiency', nullif(efficiency,'NaN'), 'sleepState', sleep_state,
             'sleepStart', to_char(sleep_start,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
             'sleepEnd', to_char(sleep_end,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
             'inBedMilli', in_bed_milli,
             'napCount', CASE WHEN jsonb_typeof(naps) = 'array' THEN jsonb_array_length(naps) ELSE 0 END,
             'workouts', coalesce((
               SELECT jsonb_agg((
                 SELECT CASE WHEN bool_or(jsonb_typeof(value) IN ('array','object')) THEN NULL
                             ELSE jsonb_object_agg(key, value) END
                   FROM jsonb_each(item)
                  WHERE key IN ('id','sportName','strain','start','end')
               ) ORDER BY ord)
                 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(workouts) = 'array'
                                                THEN workouts ELSE '[]'::jsonb END)
                      WITH ORDINALITY AS w(item, ord)
                WHERE jsonb_typeof(item) = 'object' AND item ? 'id'
             ), '[]'::jsonb)
           )
           FROM whoop_cycles WHERE user_id = $1 ORDER BY start_time DESC LIMIT 30"#,
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(database)?;
    if cycles.iter().any(|cycle| {
        cycle["workouts"]
            .as_array()
            .is_some_and(|items| items.iter().any(Value::is_null))
    }) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(json!({
        "connected": status.as_deref() == Some("connected"),
        "status": status, "lastSyncedAt": synced.map(iso), "lastError": null,
        "cycles": cycles,
    }))
    .into_response())
}
