//! Token-client custom foods, ordered by the same PostgreSQL key as pageCustomFoods.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    mobile_nutrition::{Nutrients, servings},
    pagination::{decode_text_cursor, encode_cursor, invalid, param},
};

const LIST: &str = "custom-foods";

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/nutrition/custom-foods", get(custom_foods))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Food {
    id: Uuid,
    source: String,
    name: String,
    brand: Option<String>,
    barcode: Option<String>,
    recipe_id: Option<String>,
    #[sqlx(flatten)]
    nutrients_per_100_grams: Nutrients,
    fluid_ml_per_100_grams: Option<f64>,
    #[serde(serialize_with = "servings")]
    servings: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    items: Vec<Food>,
    next_cursor: Option<String>,
}

async fn custom_foods(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let after = cursor.and_then(|value| decode_text_cursor(LIST, value));
    if cursor.is_some() && after.is_none() {
        issues.push(
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list"}),
        );
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };
    let (name, id) = after.unzip();
    // A cursor is only a position. Always scope the result to the authenticated owner.
    let mut items = sqlx::query_as::<_, Food>(
        "SELECT id, source, name, brand, barcode, servings, NULL::text AS recipe_id,
                calories_kcal::float8, protein_g::float8 AS protein_grams,
                carbs_g::float8 AS carbs_grams, fat_g::float8 AS fat_grams,
                fiber_g::float8 AS fiber_grams,
                fluid_ml_per_100g::float8 AS fluid_ml_per_100_grams
           FROM nutrition_foods
          WHERE user_id = $1 AND source = 'custom' AND deleted_at IS NULL
            AND ($2::text IS NULL OR (name, id) > ($2, $3::uuid))
          ORDER BY name, id
          LIMIT $4",
    )
    .bind(&user.id)
    .bind(name)
    .bind(id)
    .bind(limit as i64 + 1)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let next_cursor = (items.len() > limit).then(|| {
        let last = &items[limit - 1];
        encode_cursor(LIST, &last.name, &last.id.to_string())
    });
    items.truncate(limit);
    Ok(Json(Page { items, next_cursor }).into_response())
}
