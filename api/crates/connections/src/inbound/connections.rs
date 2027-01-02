//! Owner-only connections and their settings. The view omits credentials and unrelated
//! provider settings.
use axum::{Extension, extract::State};
use chrono::Utc;
use kamille_platform::{
    connections as platform,
    database::PREPARE,
    reply::{ApiError, web_json},
};
use kamille_shared::auth::User;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::service::Asked;

pub(super) async fn github_sharing(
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
    Ok(web_json(json!({
        "connected": sharing.is_some(),
        "shareTotals": sharing.unwrap_or(true),
    })))
}

/// The connections of an account as the app shows them, with what disconnecting Strava
/// would erase.
pub async fn connections(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    services: &[&str],
    asked: &Asked,
) -> Result<Vec<Value>, ApiError> {
    let now = Utc::now().naive_utc();
    let mut items = vec![];
    for connection in platform::connections(reader, user, services)
        .await
        .map_err(ApiError::mobile)?
    {
        let mut item = connection.full(now);
        if connection.service == "strava" && connection.is_linked() {
            let erased = (asked.erased_with_strava)(reader.clone(), user.to_owned()).await;
            item["erasedOnDisconnect"] = erased.map_err(ApiError::mobile)?.shown();
        }
        // Spotify can also ask for a longer wait.
        if connection.service == "spotify"
            && connection.can_sync()
            && let Some(time) = (asked.next_sync_of_spotify)(writer.clone(), user.to_owned())
                .await
                .map_err(ApiError::mobile)?
        {
            item["canSyncAt"] = json!(time);
        }
        items.push(item);
    }
    Ok(items)
}
