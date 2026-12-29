//! The app remembers foods only, with the last logged serving and quantity.
use std::collections::HashSet;

use axum::{Extension, Json, Router, extract::State, routing::get};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{ApiError, User, database::PREPARE, nutrition::js_trim};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/nutrition/foods/recent", get(recent_foods))
        .route("/api/v1/nutrition/photo-uploads", get(open_uploads))
}

/// The uploads that can still be finished, as listOpenMealPhotoUploads finds
/// them. Only the gateway can read where a file is kept and sign its address.
async fn open_uploads(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let ids = sqlx::query_scalar::<_, Uuid>(
        "SELECT u.id FROM public.nutrition_meal_photo_uploads u
           JOIN public.storage_files f ON f.id=u.file_id
          WHERE u.user_id=$1 AND u.status IN ('pending','processing')
            AND u.expires_at > clock_timestamp() AT TIME ZONE 'UTC' AND f.deleted_at IS NULL
          ORDER BY u.created_at, u.id LIMIT 10",
    )
    .bind(user.id)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(Json(json!({"ids":ids})))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Serving<'a> {
    label: &'a str,
    grams: f64,
    is_default: bool,
}

// readServings and withDefaultServing check the weight before the mobile
// presenter removes duplicate labels. The first surviving default wins.
pub(crate) fn servings<S: Serializer>(stored: &Value, serializer: S) -> Result<S::Ok, S::Error> {
    let mut seen = HashSet::new();
    let mut choices = Vec::new();
    let mut has_hundred = false;
    let mut has_default = false;
    for item in stored.as_array().into_iter().flatten() {
        let (Some(label), Some(grams)) = (item["label"].as_str(), item["gramWeight"].as_f64())
        else {
            continue;
        };
        let label = js_trim(label);
        if label.is_empty() || grams <= 0.0 {
            continue;
        }
        has_hundred |= (grams - 100.0).abs() < 0.01;
        if !seen.insert(label.to_lowercase()) {
            continue;
        }
        let is_default = !has_default && item["isDefault"] == true;
        has_default |= is_default;
        choices.push(Serving {
            label,
            grams,
            is_default,
        });
    }
    if !has_hundred && !seen.contains("100 g") {
        choices.push(Serving {
            label: "100 g",
            grams: 100.0,
            is_default: false,
        });
    }
    if !has_default {
        choices[0].is_default = true;
    }
    choices.serialize(serializer)
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Nutrients {
    calories_kcal: f64,
    protein_grams: f64,
    carbs_grams: f64,
    fat_grams: f64,
    fiber_grams: f64,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecentFood {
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
    last_serving_label: Option<String>,
    last_quantity: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecentFoods {
    items: Vec<RecentFood>,
    next_cursor: Option<String>,
}

pub(crate) async fn recent_foods(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<RecentFoods>, ApiError> {
    // Quick adds and snapshot-only meals count toward the 60-entry window.
    // Resolve an edited recipe to its owner's live food before deduplication.
    let rows = sqlx::query_as::<_, RecentFood>(
        "WITH recent AS (
             SELECT id, food_id, entry_kind, serving_label, serving_quantity, created_at
             FROM nutrition_log_entries
             WHERE user_id = $1 AND deleted_at IS NULL
             ORDER BY created_at DESC, id DESC LIMIT 60
         )
         SELECT f.id, f.source, f.name, f.brand, f.barcode, f.servings,
                CASE WHEN f.source = 'recipe' THEN f.external_id END AS recipe_id,
                f.calories_kcal::float8, f.protein_g::float8 AS protein_grams,
                f.carbs_g::float8 AS carbs_grams, f.fat_g::float8 AS fat_grams,
                f.fiber_g::float8 AS fiber_grams,
                f.fluid_ml_per_100g::float8 AS fluid_ml_per_100_grams,
                e.serving_label AS last_serving_label, e.serving_quantity::float8 AS last_quantity
         FROM recent e
         JOIN nutrition_foods old ON old.id = e.food_id
             AND (old.user_id = $1 OR old.user_id IS NULL)
         JOIN nutrition_foods f ON f.id = CASE
             WHEN old.deleted_at IS NULL THEN old.id
             WHEN old.source = 'recipe' AND old.external_id <> '' THEN (
                 SELECT id FROM nutrition_foods
                 WHERE user_id = $1 AND source = 'recipe' AND external_id = old.external_id
                   AND deleted_at IS NULL
             ) END
         WHERE e.entry_kind <> 'quick_add'
         ORDER BY e.created_at DESC, e.id DESC",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;

    let mut seen = HashSet::new();
    let items = rows
        .into_iter()
        .filter(|food| seen.insert(food.id))
        .take(12)
        .collect();
    Ok(Json(RecentFoods {
        items,
        next_cursor: None,
    }))
}
