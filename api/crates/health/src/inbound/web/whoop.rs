//! The website lists the owner's latest 30 cycles, including repeated local days.
use crate::{core::whoop::listed, outbound::whoop};
use axum::{Extension, Json, Router, extract::State, routing::get};
use kamille_platform::{contract::Repeat, database::Error, reply::ApiError};
use kamille_shared::{auth::User, dates::iso};
use serde_json::{Value, json};
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/health/whoop", get(page))
}

/// A repeat is always safe: this only reads.
fn failure(error: Error) -> ApiError {
    ApiError::database(error, "Failed to load Whoop").repeat(Repeat::Safe)
}

async fn page(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let account = whoop::account(&pool, &user.id).await.map_err(failure)?;
    let (status, synced) = account.unwrap_or_default();
    // The sentence that the app shows beside the days, and never the stored error.
    let connection = whoop::connection(&pool, &user.id).await.map_err(failure)?;
    let error = connection.map(|mut whoop| whoop["error"].take());
    let mut cycles = whoop::cycles(&pool, &user.id).await.map_err(failure)?;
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
