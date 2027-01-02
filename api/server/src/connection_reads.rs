//! Owner-only connection settings. The view omits credentials and unrelated provider
//! settings.
use axum::{Extension, extract::State};
use serde_json::json;
use sqlx::PgPool;

use crate::{ApiError, User, database::PREPARE};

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
