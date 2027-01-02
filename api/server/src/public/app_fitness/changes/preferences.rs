//! The rest timer, and whether workouts go to Hevy.
use super::*;
use crate::database::PREPARE;
use kamille_platform::{
    connections::{self, ConnectionSwitch},
    database::Error,
};

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/fitness/preferences", patch(change))
}

async fn change(asked: Asked<true, true>) -> Response {
    again(save(&asked).await.unwrap_or_else(|refused| refused))
}

// A failed connection check rolls back both the rest setting and receipt.
async fn save(asked: &Asked<true, true>) -> Result<Response, Response> {
    let (key, hash) = asked.key()?;
    let fields = &asked.input.fields;
    let rest = fields
        .get("defaultRestSeconds")
        .map(|v| {
            v.as_i64()
                .filter(|n| (15..=900).contains(n))
                .map(|n| n as i32)
                .ok_or_else(|| invalid(true, "defaultRestSeconds", "Expected 15 to 900 seconds"))
        })
        .transpose()?;
    let hevy = fields
        .get("sendWorkoutsToHevy")
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_bool()
                .ok_or_else(|| invalid(true, "sendWorkoutsToHevy", "Expected a boolean"))
        })
        .transpose()?;
    let mut tx = asked.writer.begin().await.map_err(lost)?;
    let r: Value = sqlx::query_scalar(
        "SELECT public.kamille_api_write_fitness_preferences($1,$2,NULL,NULL,NULL,$3,$4,$5)",
    )
    .bind(&asked.user.id)
    .bind(Uuid::new_v4())
    .bind(rest)
    .bind(key)
    .bind(hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        if e.as_database_error().and_then(|db| db.code()).as_deref() == Some("K0002") {
            key_reused()
        } else {
            crate::ApiError::mobile(e).into_response()
        }
    })?;
    let replayed = r["replayed"].as_bool().ok_or_else(failed)?;
    if !replayed && let Some(enabled) = hevy {
        match connections::switch(&mut *tx, &asked.user.id, ConnectionSwitch::Hevy, enabled).await {
            Ok(true) => {}
            Ok(false) => {
                return Err((StatusCode::CONFLICT,Json(json!({"error":{"code":"not_connected","message":"Hevy is not connected.","details":{"service":"hevy"}}}))).into_response());
            }
            Err(Error::Unusable) => return Err(failed()),
            Err(e) => return Err(crate::ApiError::mobile(e).into_response()),
        }
    }
    tx.commit().await.map_err(lost)?;
    if !replayed
        && hevy == Some(true)
        && let Ok(redis) = std::env::var("REDIS_URL")
        && kamille_api::jobs::effects::hevy_drain(&asked.user.id, &redis)
            .await
            .is_err()
    {
        tracing::warn!("Hevy export deferred to the next scheduled sync");
    }
    let mut response = crate::mobile::fitness_preferences(
        State(asked.reader.clone()),
        Extension(asked.user.clone()),
    )
    .await
    .into_response();
    if replayed && response.status().is_success() {
        mark_replayed(&mut response);
    }
    Ok(response)
}
