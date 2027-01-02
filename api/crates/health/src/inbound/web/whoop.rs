//! The website lists the owner's latest 30 cycles, including repeated local days.
use crate::core::whoop::listed;
use axum::{Extension, Json, Router, extract::State, routing::get};
use chrono::NaiveDateTime;
use kamille_platform::{
    connections,
    contract::Repeat,
    database::{Error, record},
    reply::ApiError,
};
use kamille_shared::{auth::User, dates::iso};
use serde_json::{Value, json};
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/health/whoop", get(whoop))
}

/// A repeat is always safe: this only reads.
fn failure(error: impl Into<Error>) -> ApiError {
    ApiError::database(error, "Failed to load Whoop").repeat(Repeat::Safe)
}

async fn whoop(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    // This view excludes deleted connections.
    let (status, synced) = record::<(Option<String>, Option<NaiveDateTime>)>(
        "SELECT status, last_synced_at
           FROM public.kamille_api_mobile_whoop WHERE user_id = $1",
    )
    .bind(&user.id)
    .fetch_optional(&pool)
    .await
    .map_err(failure)?
    .unwrap_or_default();
    // The sentence that the app shows beside the days, and never the stored error.
    let connection = connections::connections(&pool, &user.id, &["whoop"])
        .await
        .map_err(failure)?;
    let error = connection
        .first()
        .map(|whoop| whoop.brief()["error"].take());

    // Only return the nap count and known workout fields. Preserve missing
    // keys vs explicit nulls. As in the app, a nested value counts as none. The
    // payload stays in the database.
    let cycles = record::<(Value, i64)>(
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
                 SELECT jsonb_object_agg(key, CASE WHEN jsonb_typeof(item->key) IN ('array','object')
                                                   THEN 'null'::jsonb ELSE item->key END)
                   FROM unnest(ARRAY['id','sportName','strain','start','end']) AS key
                  WHERE item ? key
               ) ORDER BY ord)
                 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(workouts) = 'array'
                                                THEN workouts ELSE '[]'::jsonb END)
                      WITH ORDINALITY AS w(item, ord)
                WHERE jsonb_typeof(item) = 'object'
             ), '[]'::jsonb)
           ), (
             SELECT count(*)
               FROM jsonb_array_elements(CASE WHEN jsonb_typeof(workouts) = 'array'
                                              THEN workouts ELSE '[]'::jsonb END) AS item
              WHERE EXISTS (
                SELECT FROM unnest(ARRAY['id','sportName','strain','start','end']) AS key
                 WHERE jsonb_typeof(item->key) IN ('array','object'))
           )
           FROM whoop_cycles WHERE user_id = $1 ORDER BY start_time DESC, id LIMIT 30"#,
    )
    .bind(&user.id)
    .fetch_all(&pool)
    .await
    .map_err(failure)?;
    let odd: i64 = cycles.iter().map(|(_, odd)| odd).sum();
    if odd > 0 {
        tracing::warn!(
            workouts = odd,
            "WHOOP workouts have values of an unknown form"
        );
    }
    let mut cycles: Vec<Value> = cycles.into_iter().map(|(cycle, _)| cycle).collect();
    for cycle in &mut cycles {
        if let Some(workouts) = cycle["workouts"].as_array_mut() {
            workouts.retain(listed);
        }
    }
    Ok(Json(json!({
        "connected": status.as_deref() == Some("connected"),
        "status": status, "lastSyncedAt": synced.map(iso), "lastError": error,
        "cycles": cycles,
    })))
}
