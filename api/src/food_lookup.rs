//! Resolve stored barcodes before the caller attempts a provider lookup.
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use sqlx::PgPool;

use crate::{
    ApiError, User,
    mobile_custom_foods::Food as MobileFood,
    nutrition::{FOOD_COLUMNS, Food},
    pagination::invalid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/foods/barcode/{code}", get(web::<false>))
        .route(
            "/api/v1/nutrition/foods/barcode/{code}",
            get(mobile::<false>),
        )
}

// Keep the indexed barcode column intact. A provider can store the same
// digits padded to any width from 8 to 14, even for an all-zero code.
pub(crate) fn written_forms(code: &str) -> Vec<String> {
    let digits = code.trim_start_matches('0');
    (digits.len().max(8)..=14)
        .map(|width| format!("{digits:0>width$}"))
        .collect()
}

fn mobile_alternate(code: &str) -> Option<String> {
    match code.len() {
        12 => Some(format!("0{code}")),
        13 => code.strip_prefix('0').map(str::to_owned),
        _ => None,
    }
}

// Personal foods outrank the shared catalog, then the exact scan wins.
// Only mobile gives the equivalent UPC-A/EAN-13 spelling second priority.
// Bun breaks ties by unspecified database order. Let it resolve those itself.
const MATCHES: &str = "
    WITH best AS (
        SELECT id FROM nutrition_foods
        WHERE (user_id = $1 OR user_id IS NULL) AND deleted_at IS NULL
          AND barcode = ANY($2::text[])
        ORDER BY user_id IS NULL,
                 CASE WHEN barcode = $3 THEN 0 WHEN barcode = $4 THEN 1 ELSE 2 END
        FETCH FIRST ROW WITH TIES
    )
";

pub(crate) async fn web<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let code: String = raw.chars().filter(char::is_ascii_digit).collect();
    if !(8..=14).contains(&code.len()) {
        return Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Barcode must be 8 to 14 digits",
        ));
    }

    // Last logged includes older snapshots of this account's recipe. Never
    // take another account's serving, even for a shared catalog food.
    let food = sqlx::query_as::<_, Food>(&format!(
        "{MATCHES}
         SELECT {FOOD_COLUMNS}
         FROM nutrition_foods f
         JOIN best ON best.id = f.id AND ((SELECT count(*) FROM best) = 1 OR $5)
         LEFT JOIN LATERAL (
             SELECT log.serving_label, log.serving_quantity, log.gram_weight, log.volume_ml
             FROM nutrition_log_entries log
             JOIN nutrition_foods old ON old.id = log.food_id
             WHERE log.user_id = $1 AND log.deleted_at IS NULL
               AND (old.id = f.id OR (
                   f.source = 'recipe' AND f.external_id <> ''
                   AND old.user_id = $1 AND old.source = 'recipe'
                   AND old.external_id = f.external_id
               ))
             ORDER BY log.created_at DESC, log.id DESC
             LIMIT 1
         ) e ON true ORDER BY f.id LIMIT 1"
    ))
    .bind(&user.id)
    .bind(written_forms(&code))
    .bind(&code)
    .bind(None::<&str>)
    .bind(DIRECT)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to look up barcode"))?;
    Ok(match food {
        Some(food) => Json(json!({ "food": food })).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

pub(crate) async fn mobile<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(code): Path<String>,
) -> Result<Response, ApiError> {
    if !(8..=14).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(invalid(vec![json!({
            "path": "code", "message": "code must be 8 to 14 digits"
        })]));
    }
    let food = sqlx::query_as::<_, MobileFood>(&format!(
        "{MATCHES}
         SELECT f.id, f.source, f.name, f.brand, f.barcode, f.servings,
                CASE WHEN f.source = 'recipe' THEN f.external_id END AS recipe_id,
                f.calories_kcal::float8, f.protein_g::float8 AS protein_grams,
                f.carbs_g::float8 AS carbs_grams, f.fat_g::float8 AS fat_grams,
                f.fiber_g::float8 AS fiber_grams,
                f.fluid_ml_per_100g::float8 AS fluid_ml_per_100_grams
         FROM nutrition_foods f
         JOIN best ON best.id = f.id AND ($5 OR (SELECT count(*) FROM best) = 1) ORDER BY f.id LIMIT 1"
    ))
    .bind(&user.id)
    .bind(written_forms(&code))
    .bind(&code)
    .bind(mobile_alternate(&code))
    .bind(DIRECT)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(match food {
        Some(food) => Json(food).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_cover_only_legal_widths_without_dropping_significant_digits() {
        assert_eq!(
            written_forms("00000000"),
            (8..=14).map(|n| "0".repeat(n)).collect::<Vec<_>>()
        );
        assert_eq!(written_forms("12345678901234"), ["12345678901234"]);
        assert_eq!(
            written_forms("00123456789012"),
            ["123456789012", "0123456789012", "00123456789012"]
        );
    }

    #[test]
    fn mobile_prioritizes_only_the_upc_ean_pair() {
        assert_eq!(
            mobile_alternate("123456789012").as_deref(),
            Some("0123456789012")
        );
        assert_eq!(
            mobile_alternate("0123456789012").as_deref(),
            Some("123456789012")
        );
        assert_eq!(mobile_alternate("1234567890123"), None);
        assert_eq!(mobile_alternate("00123456789012"), None);
    }
}
