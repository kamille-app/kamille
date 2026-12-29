//! Signed-in food pickers. Goals and fluid-goal are writes in the web API.
use std::collections::HashSet;

use axum::{Extension, Json, Router, extract::State, routing::get};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Row, postgres::PgRow};
use uuid::Uuid;

use crate::{ApiError, User};

// ECMAScript trim includes the BOM and excludes NEXT LINE.
pub(crate) fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
}

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/foods/custom", get(custom))
        .route("/api/nutrition/foods/recipes", get(recipes))
        .route("/api/nutrition/foods/recents", get(recents))
        .route("/api/recipes/sharing", get(sharing))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Serving<'a> {
    label: &'a str,
    gram_weight: f64,
    is_default: bool,
}

// Mirror readServings, including legacy foods without a usable serving.
fn servings<S: Serializer>(value: &Value, serializer: S) -> Result<S::Ok, S::Error> {
    let mut servings: Vec<_> = value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let label = js_trim(item.get("label")?.as_str()?);
            let gram_weight = item.get("gramWeight")?.as_f64()?;
            (!label.is_empty() && gram_weight > 0.0).then_some(Serving {
                label,
                gram_weight,
                is_default: item.get("isDefault").and_then(Value::as_bool) == Some(true),
            })
        })
        .collect();
    if servings.is_empty() {
        servings.push(Serving {
            label: "100 g",
            gram_weight: 100.0,
            is_default: true,
        });
    } else if !servings.iter().any(|item| item.is_default) {
        servings[0].is_default = true;
    }
    servings.serialize(serializer)
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Food {
    pub(crate) id: Uuid,
    source: String,
    external_id: Option<String>,
    barcode: Option<String>,
    name: String,
    brand: Option<String>,
    calories_kcal: f64,
    protein_g: f64,
    carbs_g: f64,
    fat_g: f64,
    fiber_g: f64,
    #[serde(serialize_with = "servings")]
    servings: Value,
    extra_nutrients: Option<Value>,
    fluid_ml_per_100g: Option<f64>,
    last_logged: Option<Value>,
}

// Both pickers return the current food and the amount from the original log.
pub(crate) const FOOD_COLUMNS: &str = "
    f.id, f.source, f.external_id, f.barcode, f.name, f.brand,
    f.calories_kcal::float8, f.protein_g::float8, f.carbs_g::float8,
    f.fat_g::float8, f.fiber_g::float8, f.servings, f.extra_nutrients,
    f.fluid_ml_per_100g::float8,
    CASE WHEN e.serving_quantity IS NOT NULL THEN jsonb_build_object(
        'servingLabel', e.serving_label, 'servingQuantity', e.serving_quantity,
        'gramWeight', e.gram_weight, 'volumeMl', e.volume_ml
    ) END AS last_logged";

#[derive(Serialize)]
struct Foods {
    foods: Vec<Food>,
}

async fn custom(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Foods>, ApiError> {
    own_foods(&pool, &user.id, "custom", "Failed to list custom foods").await
}

async fn recipes(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Foods>, ApiError> {
    own_foods(&pool, &user.id, "recipe", "Failed to list recipe foods").await
}

async fn own_foods(
    pool: &PgPool,
    user_id: &str,
    source: &str,
    error: &'static str,
) -> Result<Json<Foods>, ApiError> {
    // Edits replace a recipe's food row but keep its external ID. Include
    // obsolete versions only when looking up the latest non-deleted log.
    let foods = sqlx::query_as(&format!(
        "WITH latest AS (
            SELECT DISTINCT ON (picker_key)
                   CASE WHEN old.source = 'recipe' THEN coalesce(old.external_id, 'null')
                        ELSE old.id::text END AS picker_key,
                   log.serving_label, log.serving_quantity, log.gram_weight, log.volume_ml
            FROM nutrition_log_entries log
            JOIN nutrition_foods old ON old.id = log.food_id
            WHERE log.user_id = $1 AND log.deleted_at IS NULL
              AND old.user_id = $1 AND old.source = $2
            ORDER BY picker_key, log.created_at DESC, log.id DESC
         )
         SELECT {FOOD_COLUMNS}
         FROM nutrition_foods f
         LEFT JOIN latest e ON e.picker_key =
             CASE WHEN f.source = 'recipe' THEN coalesce(f.external_id, 'null') ELSE f.id::text END
         WHERE f.user_id = $1 AND f.source = $2 AND f.deleted_at IS NULL
         ORDER BY f.name"
    ))
    .bind(user_id)
    .bind(source)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::database(e, error))?;
    Ok(Json(Foods { foods }))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QuickAdd {
    #[sqlx(rename = "food_name")]
    name: String,
    #[sqlx(rename = "quick_calories")]
    calories_kcal: f64,
    #[sqlx(rename = "quick_protein")]
    protein_g: f64,
    #[sqlx(rename = "quick_carbs")]
    carbs_g: f64,
    #[sqlx(rename = "quick_fat")]
    fat_g: f64,
    #[sqlx(rename = "quick_fiber")]
    fiber_g: f64,
    volume_ml: Option<f64>,
}

impl QuickAdd {
    pub(crate) fn key(&self) -> String {
        let name = js_trim(&self.name).to_lowercase();
        if name == "quick add" {
            format!(
                "{name}:{}:{}:{}:{}",
                self.calories_kcal, self.protein_g, self.carbs_g, self.fat_g
            )
        } else {
            name
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Recent {
    Food {
        food: Box<Food>,
    },
    QuickAdd {
        #[serde(rename = "quickAdd")]
        quick_add: QuickAdd,
    },
}

#[derive(Serialize)]
struct Recents {
    items: Vec<Recent>,
}

async fn recents(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Recents>, ApiError> {
    // Limit the raw history before resolving edits, dropping missing foods
    // and deduplicating. Catalog foods have no owner. A friend's recipe is
    // logged as a snapshot without a food ID and cannot be offered again.
    let rows = sqlx::query(&format!(
        "WITH recent AS (
            SELECT id, entry_kind, food_id, food_name, serving_label, serving_quantity,
                   gram_weight, calories_kcal, protein_g, carbs_g, fat_g, fiber_g,
                   volume_ml, created_at
            FROM nutrition_log_entries
            WHERE user_id = $1 AND deleted_at IS NULL
            ORDER BY created_at DESC, id DESC LIMIT 150
         )
         SELECT {FOOD_COLUMNS}, e.entry_kind, e.food_name, e.volume_ml::float8,
                e.calories_kcal::float8 AS quick_calories, e.protein_g::float8 AS quick_protein,
                e.carbs_g::float8 AS quick_carbs, e.fat_g::float8 AS quick_fat,
                e.fiber_g::float8 AS quick_fiber
         FROM recent e
         LEFT JOIN nutrition_foods old ON old.id = e.food_id
             AND (old.user_id = $1 OR old.user_id IS NULL)
         LEFT JOIN nutrition_foods f ON f.id = CASE
             WHEN old.deleted_at IS NULL THEN old.id
             WHEN old.source = 'recipe' AND old.external_id <> '' THEN (
                 SELECT id FROM nutrition_foods
                 WHERE user_id = $1 AND source = 'recipe' AND external_id = old.external_id
                   AND deleted_at IS NULL
             ) END
         WHERE e.entry_kind = 'quick_add' OR f.id IS NOT NULL
         ORDER BY e.created_at DESC, e.id DESC"
    ))
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .try_map(|row: PgRow| {
        if row.try_get::<&str, _>("entry_kind")? == "quick_add" {
            Ok(Recent::QuickAdd {
                quick_add: QuickAdd::from_row(&row)?,
            })
        } else {
            Ok(Recent::Food {
                food: Box::new(Food::from_row(&row)?),
            })
        }
    })
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to list recent foods"))?;

    let mut foods = HashSet::new();
    let mut quick_adds = HashSet::new();
    let items = rows
        .into_iter()
        .filter(|item| match item {
            Recent::Food { food } => foods.insert(food.id),
            Recent::QuickAdd { quick_add } => quick_adds.insert(quick_add.key()),
        })
        .take(25)
        .collect();
    Ok(Json(Recents { items }))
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
    let (default_visibility, followers, private): (String, i64, i64) = sqlx::query_as(
        "SELECT COALESCE((SELECT recipes_visibility FROM user_social_settings WHERE user_id = $1), 'followers'),
                count(*) FILTER (WHERE visibility = 'followers'),
                count(*) FILTER (WHERE visibility = 'private')
         FROM recipes WHERE user_id = $1"
    )
    .bind(user)
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await?;
    Ok(
        json!({"defaultVisibility": default_visibility, "counts": {"followers": followers, "private": private}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn servings_drop_invalid_rows_and_preserve_explicit_defaults() {
        #[derive(Serialize)]
        struct List(#[serde(serialize_with = "servings")] Value);
        let list = List(json!([
            {"label": "  ", "gramWeight": 20},
            {"label": "bad", "gramWeight": "20"},
            {"label": " cup ", "gramWeight": 250},
            {"label": "mug", "gramWeight": 360, "isDefault": true}
        ]));
        assert_eq!(
            json!(list),
            json!([
                {"label": "cup", "gramWeight": 250.0, "isDefault": false},
                {"label": "mug", "gramWeight": 360.0, "isDefault": true}
            ])
        );
        assert_eq!(
            json!(List(Value::Null)),
            json!([
                {"label": "100 g", "gramWeight": 100.0, "isDefault": true}
            ])
        );
    }

    #[test]
    fn only_unnamed_quick_adds_are_distinguished_by_macros() {
        let key = |name: &str, calories_kcal| {
            QuickAdd {
                name: name.into(),
                calories_kcal,
                protein_g: 1.5,
                carbs_g: 5.0,
                fat_g: 0.0,
                fiber_g: 0.5,
                volume_ml: None,
            }
            .key()
        };
        assert_eq!(key(" Tea ", 90.0), key("tea", 120.0));
        assert_eq!(key("\u{feff}Tea\u{feff}", 90.0), key("tea", 120.0));
        assert_ne!(key("\u{85}Tea", 90.0), key("tea", 120.0));
        assert_ne!(key("Quick add", 90.0), key("quick add", 120.0));
    }
}
