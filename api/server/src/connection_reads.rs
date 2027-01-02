//! Owner-only connections and their settings. The view omits credentials and unrelated
//! provider settings.
use axum::{Extension, extract::State};
use chrono::Utc;
use kamille_platform::connections as platform;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{ApiError, User, database::PREPARE, stored_reads::erased_with_strava};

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

/// The connections of an account as the app shows them, with what disconnecting Strava
/// would erase.
pub(crate) async fn connections(
    pool: &PgPool,
    user: &str,
    services: &[&str],
) -> Result<Vec<Value>, ApiError> {
    let now = Utc::now().naive_utc();
    let mut items = vec![];
    for connection in platform::connections(pool, user, services)
        .await
        .map_err(ApiError::mobile)?
    {
        let mut item = connection.full(now);
        if connection.service == "strava" && connection.is_linked() {
            item["erasedOnDisconnect"] = erased_with_strava(pool, user)
                .await
                .map_err(ApiError::mobile)?;
        }
        items.push(item);
    }
    Ok(items)
}
