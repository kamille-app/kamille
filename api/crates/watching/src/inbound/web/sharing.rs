//! Who sees the shelf. The change is still in `api/server`, with the other changes of the
//! website.
use super::failure;
use crate::outbound::sharing;
use axum::{Extension, Json, Router, extract::State, routing::get};
use kamille_platform::reply::ApiError;
use kamille_shared::auth::User;
use serde_json::{Value, json};
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/watching/sharing", get(read))
}

async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let sharing = sharing::sharing(&pool, &user.id)
        .await
        .map_err(|e| failure(e, "Failed to load sharing"))?;
    Ok(Json(json!({ "sharing": sharing })))
}
