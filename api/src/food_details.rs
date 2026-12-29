//! Stored foods by UUID. Provider lookups stay with the web service.
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use sqlx::PgPool;

use crate::{ApiError, User, mobile::not_found, mobile_custom_foods::Food, parse_uuid};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/nutrition/foods/{id}", get(detail))
}

// The gateway only forwards UUID-shaped IDs. If a provider ID ever reaches
// this route, defer to Bun so it can look up the provider food.
fn provider_id(raw: &str) -> bool {
    raw.split_once(':').is_some_and(|(source, digits)| {
        matches!(source, "usda" | "open_food_facts")
            && (1..=64).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_digit())
    })
}

pub(crate) async fn detail(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(&raw) else {
        return Ok(if provider_id(&raw) {
            StatusCode::NO_CONTENT.into_response()
        } else {
            not_found("Food not found.")
        });
    };

    // entryFood retains old recipe versions for historical entries. Resolve
    // the requested snapshot itself and keep the ownership check on all rows.
    let food = sqlx::query_as::<_, Food>(
        "SELECT id, source, name, brand, barcode, servings,
                CASE WHEN source = 'recipe' THEN external_id END AS recipe_id,
                calories_kcal::float8, protein_g::float8 AS protein_grams,
                carbs_g::float8 AS carbs_grams, fat_g::float8 AS fat_grams,
                fiber_g::float8 AS fiber_grams,
                fluid_ml_per_100g::float8 AS fluid_ml_per_100_grams
           FROM nutrition_foods
          WHERE id = $1
            AND (user_id IS NULL OR user_id = $2)
            AND (deleted_at IS NULL OR source = 'recipe')",
    )
    .bind(id)
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(match food {
        Some(food) => Json(food).into_response(),
        None => not_found("Food not found."),
    })
}

#[cfg(test)]
mod tests {
    use super::provider_id;

    #[test]
    fn only_recognized_provider_ids_need_the_external_lookup() {
        assert!(provider_id("usda:12345"));
        assert!(provider_id(&format!("open_food_facts:{}", "0".repeat(64))));
        assert!(!provider_id(&format!("usda:{}", "0".repeat(65))));
        for id in ["usda:", "usda:1x", "usda:１２", "custom:5", "recent"] {
            assert!(!provider_id(id));
        }
    }
}
