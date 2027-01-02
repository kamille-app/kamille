//! Who sees new recipes, and how many are shared.
use axum::{Extension, Json, Router, extract::State, routing::get};
use kamille_platform::preferences::{self, Shared};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{ApiError, User};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/recipes/sharing", get(sharing))
}

async fn sharing(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let sharing = sharing_of(&pool, &user.id)
        .await
        .map_err(|e| ApiError::database(e, "Failed to load recipe sharing"))?;
    Ok(Json(json!({ "sharing": sharing })))
}

pub(crate) async fn sharing_of(pool: &PgPool, user: &str) -> Result<Value, sqlx::Error> {
    let default_visibility = preferences::default_visibility(pool, user, Shared::Recipes).await?;
    let (followers, private): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE visibility = 'followers'),
                count(*) FILTER (WHERE visibility = 'private')
         FROM recipes WHERE user_id = $1",
    )
    .bind(user)
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await?;
    Ok(
        json!({"defaultVisibility": default_visibility, "counts": {"followers": followers, "private": private}}),
    )
}
