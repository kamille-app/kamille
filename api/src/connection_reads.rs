//! Owner-only connection settings and status. The views omit credentials,
//! unrelated provider settings, device metadata and individual health samples.
use axum::{Extension, Json, Router, extract::State, routing::get};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{ApiError, User, database::PREPARE};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/github/sharing", get(github_sharing))
        .route("/api/integrations/apple-health", get(apple_health))
        .route("/api/v1/apple-health", get(mobile_apple_health))
}

pub(crate) async fn github_sharing(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<axum::response::Response, ApiError> {
    let sharing = sqlx::query_scalar::<_, bool>(
        "SELECT share_totals FROM public.kamille_api_github_sharing WHERE user_id = $1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load GitHub sharing"))?;
    Ok(crate::web_json(json!({
        "connected": sharing.is_some(),
        "shareTotals": sharing.unwrap_or(true),
    })))
}

fn iso(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub(crate) async fn apple_health(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<axum::response::Response, ApiError> {
    // The website never needs the mobile connection ID or the list of types.
    let row = sqlx::query_as::<_, (Option<DateTime<Utc>>, i64)>(
        "SELECT last_batch_at, sample_count FROM public.kamille_api_apple_health WHERE user_id = $1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load Apple Health"))?;
    let (last_batch, count) = row.unwrap_or_default();
    Ok(crate::web_json(json!({
        "isConnected": row.is_some(),
        "lastBatchAt": last_batch.map(iso),
        "sampleCount": count,
    })))
}

#[derive(FromRow)]
struct AppleHealth {
    public_id: Uuid,
    connected_at: DateTime<Utc>,
    last_batch_at: Option<DateTime<Utc>>,
    sample_count: i64,
    stored_bytes: i64,
    types: Value,
}

// APPLE_HEALTH_LIMITS.bytesPerAccount in src/lib/limits.ts.
const MAX_STORED_BYTES: i64 = 2 * 1024 * 1024 * 1024;

pub(crate) async fn mobile_apple_health(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let connection = sqlx::query_as::<_, AppleHealth>(
        "SELECT public_id, connected_at, last_batch_at, sample_count, stored_bytes, types
           FROM public.kamille_api_apple_health WHERE user_id = $1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let row = connection.as_ref();
    Ok(Json(json!({
        "isConnected": row.is_some(),
        "connectionId": row.map(|c| c.public_id),
        "connectedAt": row.map(|c| iso(c.connected_at)),
        "lastBatchAt": row.and_then(|c| c.last_batch_at).map(iso),
        "sampleCount": row.map_or(0, |c| c.sample_count),
        "storedBytes": row.map_or(0, |c| c.stored_bytes),
        "maxStoredBytes": MAX_STORED_BYTES,
        "types": connection.map_or_else(|| json!([]), |c| c.types),
    })))
}
