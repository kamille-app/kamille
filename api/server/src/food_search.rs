//! Food and picture search for the website and the app. The direct API merges these with remote results.
use crate::{
    ApiError, User,
    database::PREPARE,
    js_trim,
    nutrition::{FOOD_COLUMNS, Food},
    pagination::param,
};
use axum::{
    Extension, Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use sqlx::{FromRow, PgPool};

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
