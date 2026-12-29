//! Food and picture search for the website and the app. The direct API merges these with remote results.
use crate::{
    ApiError, User,
    database::PREPARE,
    nutrition::{FOOD_COLUMNS, Food, js_trim},
    pagination::param,
    parse_uuid,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::json;
use sqlx::{FromRow, PgPool};
use std::collections::HashSet;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/foods/search", get(foods::<false>))
        .route("/api/nutrition/food-pictures/search", get(pictures))
        .route("/api/v1/nutrition/foods", get(foods::<false>))
        .route(
            "/api/v1/nutrition/entries/{id}/picture-candidates",
            get(candidates),
        )
}

#[derive(FromRow)]
struct Hit {
    #[sqlx(flatten)]
    food: Food,
    ambiguous: bool,
}

pub(crate) async fn foods<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(query): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let raw = param(&query, "q").unwrap_or_default().replace('\0', "");
    let term = js_trim(&raw);
    match term.encode_utf16().count() {
        0..=1 => {
            return Err(ApiError::Web(
                StatusCode::BAD_REQUEST,
                "Enter at least 2 characters",
            ));
        }
        101.. => {
            return Err(ApiError::Web(
                StatusCode::BAD_REQUEST,
                "Search with at most 100 characters",
            ));
        }
        _ => {}
    }
    let pattern = format!("%{}%", term.replace(['%', '_'], ""));
    // Take the newest twenty *before* preferring the viewer's own foods.
    // The 21st row detects a tie at the cutoff. Preserve the original Bun
    // query when Postgres could choose a different member of a tied group.
    let rows=sqlx::query_as::<_,Hit>(&format!(
      "WITH candidates AS (
         SELECT id,updated_at FROM public.nutrition_foods
         WHERE deleted_at IS NULL AND (user_id=$1 OR user_id IS NULL) AND name ILIKE $2
         ORDER BY updated_at DESC, id LIMIT 21
       ), selected AS (
         SELECT id,count(*) OVER(PARTITION BY updated_at)>1 AS tied FROM candidates
         ORDER BY updated_at DESC, id LIMIT 20
       )
       SELECT {FOOD_COLUMNS}, (s.tied OR (f.source='recipe' AND (f.user_id IS NULL OR coalesce(f.external_id,'')=''))) AS ambiguous
       FROM selected s JOIN public.nutrition_foods f ON f.id=s.id
       LEFT JOIN LATERAL (
         SELECT log.serving_label,log.serving_quantity,log.gram_weight,log.volume_ml
           FROM public.nutrition_log_entries log JOIN public.nutrition_foods old ON old.id=log.food_id
          WHERE log.user_id=$1 AND log.deleted_at IS NULL
            AND (old.id=f.id OR (f.source='recipe' AND old.source='recipe' AND old.user_id=$1 AND old.external_id=f.external_id))
          ORDER BY log.created_at DESC,log.id DESC LIMIT 1
       ) e ON true
       ORDER BY (f.user_id IS NULL), f.updated_at DESC, f.id"
    )).bind(user.id).bind(pattern).persistent(*PREPARE).fetch_all(&pool).await
      .map_err(|e|ApiError::database(e,"Failed to search foods"))?;
    if !DIRECT && rows.iter().any(|row| row.ambiguous) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let local = rows.into_iter().map(|row| row.food).collect::<Vec<_>>();
    Ok(Json(json!({"local":local})).into_response())
}

// Request-local word IDs have no dictionary on this side. The first number
// of a brand encodes its joined spelling, followed by the individual words.
type Word = u16;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Product {
    name: Vec<Word>,
    brands: Vec<Vec<Word>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MatchInput {
    entry: Vec<Word>,
    compact: HashSet<Word>,
    descriptive: HashSet<Word>,
    amounts: HashSet<Word>,
    products: Vec<Product>,
}
impl MatchInput {
    fn likely(&self, product: &Product) -> bool {
        let mut brands = HashSet::new();
        let mut named = HashSet::new();
        for brand in &product.brands {
            let [joined, words @ ..] = brand.as_slice() else {
                continue;
            };
            if words.is_empty() {
                continue;
            }
            brands.extend(words.iter().copied());
            if self.compact.contains(joined)
                || self.entry.windows(words.len()).any(|part| part == words)
            {
                named.insert(*joined);
                named.extend(words.iter().copied());
            }
        }
        if named.is_empty() {
            return false;
        }
        // A specific flavour/line is required. All named entry details must
        // match. A size present only in the product can be omitted.
        let mut specific = false;
        for word in &self.entry {
            if self.descriptive.contains(word) && !named.contains(word) {
                specific = true;
                if !brands.contains(word) && !product.name.contains(word) {
                    return false;
                }
            }
        }
        specific
            && product.name.iter().all(|word| {
                !self.descriptive.contains(word)
                    || brands.contains(word)
                    || self.amounts.contains(word)
                    || self.entry.contains(word)
            })
    }
}
/// The app names the food by one of its entries, which must be its own.
async fn candidates(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    query: Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let missing = || crate::mobile::not_found("Entry not found.");
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing());
    };
    let own = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT FROM public.nutrition_log_entries
           WHERE id=$1 AND user_id=$2 AND deleted_at IS NULL)",
    )
    .bind(id)
    .bind(user.id)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(if own {
        pictures(query).await
    } else {
        missing()
    })
}
async fn pictures(Query(query): Query<Vec<(String, String)>>) -> Response {
    let Some(input) = param(&query, "words")
        .filter(|s| s.len() <= 6000)
        .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
        .and_then(|bytes| serde_json::from_slice::<MatchInput>(&bytes).ok())
        .filter(|m| m.entry.len() <= 64 && m.products.len() <= 50)
    else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let mut ranked = input
        .products
        .iter()
        .enumerate()
        .map(|(index, p)| (index, input.likely(p)))
        .collect::<Vec<_>>();
    ranked.sort_by_key(|(_, likely)| !*likely);
    ranked.truncate(12);
    Json(json!({"ranked":ranked})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn brand_alone_does_not_match_and_extra_flavours_matter() {
        let mut input = MatchInput {
            entry: vec![1, 2],
            compact: HashSet::from([9]),
            descriptive: HashSet::from([1, 2, 3, 4]),
            amounts: HashSet::from([4]),
            products: vec![],
        };
        let test = |name: Vec<Word>| Product {
            name,
            brands: vec![vec![9, 1, 8]],
        };
        assert!(input.likely(&test(vec![2, 4])));
        assert!(!input.likely(&test(vec![2, 3])));
        assert!(!input.likely(&test(vec![3])));
        input.entry.pop();
        assert!(!input.likely(&test(vec![1])));
    }
}
