//! Website and mobile recipe reads with viewer-scoped sharing.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    mobile::not_found,
    nutrition::js_trim,
    pagination::{decode_cursor, decode_text_cursor, encode_cursor, invalid, param},
    parse_uuid,
};

const RECIPES: &str = "recipes";
const CHECK_INS: &str = "nutrition-check-ins";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/recipes", get(web_recipes))
        .route("/api/recipes/{id}", get(web_recipe))
        .route("/api/recipes/{id}/photo", get(photo))
        .route("/api/v1/nutrition/recipes", get(recipes))
        .route("/api/v1/nutrition/recipes/{id}", get(recipe))
        .route("/api/v1/nutrition/check-ins", get(check_ins))
}

async fn photo(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let missing = || ApiError::not_found("File not found");
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    let (file_id, owner) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT r.photo_file_id,r.user_id FROM public.recipes r
          JOIN public.storage_files f ON f.id=r.photo_file_id
         WHERE r.id=$1 AND f.deleted_at IS NULL AND f.status NOT IN ('pending','failed')
           AND (f.user_id=r.user_id OR f.is_public)
           AND (r.user_id=$2 OR (r.visibility='followers' AND EXISTS(
             SELECT FROM public.kamille_api_friends WHERE owner_id=$2 AND user_id=r.user_id)))",
    )
    .bind(id)
    .bind(user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to read recipe photo"))?
    .ok_or_else(missing)?;
    Ok(Json(json!({"id":id,"fileId":file_id,"ownerId":owner})))
}

fn limit(params: &[(String, String)], issues: &mut Vec<Value>) -> Option<usize> {
    let raw = param(params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 100"}));
    }
    limit
}

fn cursor_error() -> Value {
    json!({"path": "cursor", "message": "cursor must be a nextCursor from this list"})
}

// Stored targets and recipe totals use the same five quantities, with different
// names on the wire. Do not pass through extra keys from the stored JSON.
#[derive(Deserialize, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct Macros {
    calories_kcal: f64,
    #[serde(rename(deserialize = "proteinG"))]
    protein_grams: f64,
    #[serde(rename(deserialize = "carbsG"))]
    carbs_grams: f64,
    #[serde(rename(deserialize = "fatG"))]
    fat_grams: f64,
    #[serde(rename(deserialize = "fiberG"))]
    fiber_grams: f64,
}

impl Macros {
    fn targets(value: Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        serde_json::from_value(value).ok()
    }

    fn same_targets(&self, proposed: &Self) -> bool {
        self.calories_kcal == proposed.calories_kcal
            && (self.protein_grams - proposed.protein_grams).abs() < 0.05
            && (self.carbs_grams - proposed.carbs_grams).abs() < 0.05
            && (self.fat_grams - proposed.fat_grams).abs() < 0.05
            && (self.fiber_grams - proposed.fiber_grams).abs() < 0.05
    }

    fn web(&self) -> Value {
        json!({
            "caloriesKcal": self.calories_kcal, "proteinG": self.protein_grams,
            "carbsG": self.carbs_grams, "fatG": self.fat_grams, "fiberG": self.fiber_grams,
        })
    }

    fn per_serving(&self, servings: i32) -> Self {
        let portion = |value| per_serving(value, servings);
        Self {
            calories_kcal: portion(self.calories_kcal),
            protein_grams: portion(self.protein_grams),
            carbs_grams: portion(self.carbs_grams),
            fat_grams: portion(self.fat_grams),
            fiber_grams: portion(self.fiber_grams),
        }
    }
}

fn per_serving(value: f64, servings: i32) -> f64 {
    let scaled = value / f64::from(servings) * 100.0;
    // Math.round resolves halfway values toward positive infinity.
    (scaled.floor() + f64::from(scaled - scaled.floor() >= 0.5)) / 100.0
}

#[derive(FromRow)]
struct CheckIn {
    id: Uuid,
    date: NaiveDate,
    status: String,
    logged_days: i32,
    weigh_in_days: i32,
    previous_expenditure_kcal: f64,
    expenditure_kcal: f64,
    trend_weight_kg: Option<f64>,
    previous_targets: Value,
    proposed_targets: Value,
    applied_targets: Option<Value>,
    decided_at: Option<String>,
}

impl CheckIn {
    fn present(self) -> Value {
        let current = Macros::targets(self.previous_targets);
        let proposed = Macros::targets(self.proposed_targets);
        let keep = current
            .as_ref()
            .zip(proposed.as_ref())
            .is_some_and(|(a, b)| a.same_targets(b));
        json!({
            "id": self.id, "date": self.date, "status": self.status,
            "loggedDays": self.logged_days, "weighInDays": self.weigh_in_days,
            "previousExpenditureKcal": self.previous_expenditure_kcal,
            "expenditureKcal": self.expenditure_kcal, "trendWeightKg": self.trend_weight_kg,
            "currentTargets": current, "proposedTargets": proposed,
            "appliedTargets": self.applied_targets.and_then(Macros::targets),
            "keepRecommended": keep, "decidedAt": self.decided_at,
        })
    }
}

fn check_in_cursor(raw: &str) -> Option<(NaiveDate, Uuid)> {
    let (day, id) = decode_text_cursor(CHECK_INS, raw)?;
    let date = day.parse::<NaiveDate>().ok()?;
    // Match isCalendarDate, including Date.UTC's treatment of years 00–99.
    (day.len() == 10 && !day.starts_with("00") && date.to_string() == day).then_some((date, id))
}

pub(crate) async fn check_ins(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let limit = limit(&params, &mut issues);
    let cursor = param(&params, "cursor");
    let after = cursor.and_then(check_in_cursor);
    if cursor.is_some() && after.is_none() {
        issues.push(cursor_error());
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };
    let (date, id) = after.unzip();
    let mut rows = sqlx::query_as::<_, CheckIn>(
        r#"SELECT id, scheduled_for AS date, status, adherence_logged_days AS logged_days,
                  adherence_weigh_in_days AS weigh_in_days, previous_expenditure_kcal::float8,
                  new_expenditure_kcal::float8 AS expenditure_kcal, trend_weight_kg::float8,
                  previous_targets, proposed_targets, applied_targets,
                  to_char(decided_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS decided_at
             FROM nutrition_check_ins
            WHERE user_id = $1 AND status <> 'pending'
              AND ($2::date IS NULL OR (scheduled_for, id) < ($2, $3::uuid))
            ORDER BY scheduled_for DESC, id DESC LIMIT $4"#,
    )
    .bind(&user.id)
    .bind(date)
    .bind(id)
    .bind(limit as i64 + 1)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let next = (rows.len() > limit).then(|| {
        let last = &rows[limit - 1];
        encode_cursor(CHECK_INS, &last.date.to_string(), &last.id.to_string())
    });
    rows.truncate(limit);
    let items: Vec<_> = rows.into_iter().map(CheckIn::present).collect();
    Ok(Json(json!({"items": items, "nextCursor": next})).into_response())
}

// Only test whether Bun must resolve a picture. No file paths or keys are read.
const SUMMARY: &str = r#"r.id, r.name, r.description, r.servings, r.visibility,
    r.prep_minutes, r.cook_minutes, r.total_calories_kcal::float8 AS calories_kcal,
    r.total_protein_g::float8 AS protein_grams, r.total_carbs_g::float8 AS carbs_grams,
    r.total_fat_g::float8 AS fat_grams, r.total_fiber_g::float8 AS fiber_grams,
    to_char(r.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS updated_at,
    to_char(r.updated_at, 'YYYY-MM-DD HH24:MI:SS.US') AS position,
    u.username, u.name AS owner_name, u.first_name, u.last_name,
    (r.photo_file_id IS NOT NULL OR u.has_picture) AS needs_image"#;
const OWNED: &str =
    "FROM recipes r JOIN kamille_api_recipe_owners u ON u.id = r.user_id WHERE r.user_id = $1";

#[derive(FromRow)]
struct Recipe {
    id: Uuid,
    name: String,
    description: Option<String>,
    servings: i32,
    visibility: String,
    prep_minutes: Option<i32>,
    cook_minutes: Option<i32>,
    #[sqlx(flatten)]
    totals: Macros,
    updated_at: String,
    position: String,
    username: Option<String>,
    owner_name: String,
    first_name: Option<String>,
    last_name: Option<String>,
    needs_image: bool,
}

impl Recipe {
    fn display_name(&self) -> String {
        if let (Some(first), Some(last)) = (&self.first_name, &self.last_name)
            && !first.is_empty()
            && !last.is_empty()
        {
            let both = format!("{first} {last}");
            let name = js_trim(&both);
            if !name.is_empty() {
                return name.to_owned();
            }
        }
        if !self.owner_name.is_empty() {
            return self.owner_name.clone();
        }
        self.username
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown User".into())
    }

    fn minutes(&self) -> Option<i32> {
        self.prep_minutes
            .or(self.cook_minutes)
            .map(|_| self.prep_minutes.unwrap_or_default() + self.cook_minutes.unwrap_or_default())
    }

    fn web_base(&self, owner: &str) -> Value {
        json!({
            "id": self.id, "name": self.name, "description": self.description,
            "photo": null, "servings": self.servings, "visibility": self.visibility,
            "isOwner": true, "updatedAt": self.updated_at,
            "owner": {"id":owner, "username": self.username, "name": self.display_name(), "image":null}
        })
    }

    fn present(&self, owner: &str) -> Value {
        json!({
            "id": self.id, "name": self.name, "description": self.description, "photo": null,
            "servings": self.servings, "totalMinutes": self.minutes(),
            "nutrientsPerServing": self.totals.per_serving(self.servings),
            "visibility": if self.visibility == "followers" { "friends" } else { &self.visibility },
            "isMine": true,
            "owner": {"id": owner, "username": self.username, "displayName": self.display_name(), "avatarUrl": null},
            "updatedAt": self.updated_at,
        })
    }
}

struct AppPage<'a> {
    limit: usize,
    q: &'a str,
    after: Option<(String, Uuid)>,
    friends: bool,
}
#[allow(clippy::result_large_err)]
fn app_query(params: &[(String, String)]) -> Result<AppPage<'_>, Response> {
    let mut issues = Vec::new();
    let limit = limit(params, &mut issues);
    let cursor = param(params, "cursor");
    let after = cursor.and_then(|raw| decode_cursor(RECIPES, raw));
    if cursor.is_some() && after.is_none() {
        issues.push(cursor_error());
    }
    let scope = param(params, "scope").unwrap_or("mine");
    if !matches!(scope, "mine" | "friends") {
        issues.push(json!({"path":"scope","message":"scope must be one of mine, friends"}));
    }
    let q = js_trim(param(params, "q").unwrap_or(""));
    if q.encode_utf16().count() > 100 || q.contains('\0') {
        issues.push(json!({"path":"q","message":"q must be at most 100 characters"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Err(invalid(issues));
    };
    Ok(AppPage {
        limit,
        q,
        after,
        friends: scope == "friends",
    })
}
pub(crate) async fn recipes(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let AppPage {
        limit,
        q,
        after,
        friends,
    } = match app_query(&params) {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    if friends {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let mut rows = owner_page(&pool, &user.id, q, after, limit)
        .await
        .map_err(ApiError::mobile)?;
    let next = (rows.len() > limit).then(|| {
        let last = &rows[limit - 1];
        encode_cursor(RECIPES, &last.position, &last.id.to_string())
    });
    rows.truncate(limit);
    if rows.iter().any(|r| r.needs_image) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let items: Vec<_> = rows.iter().map(|r| r.present(&user.id)).collect();
    Ok(Json(json!({"items": items, "nextCursor": next})).into_response())
}

async fn owner_page(
    pool: &PgPool,
    owner: &str,
    q: &str,
    after: Option<(String, Uuid)>,
    limit: usize,
) -> Result<Vec<Recipe>, sqlx::Error> {
    let term = q.replace(['%', '_', '\\'], "");
    let (at, id) = after.unzip();
    let sql = format!(
        "SELECT {SUMMARY} {OWNED}
           AND ($2::text IS NULL OR r.name ILIKE $2 OR r.description ILIKE $2)
           AND ($3::text IS NULL OR r.updated_at < $3::timestamp
                OR (r.updated_at = $3::timestamp AND r.id > $4::uuid))
         ORDER BY r.updated_at DESC, r.id LIMIT $5"
    );
    sqlx::query_as::<_, Recipe>(&sql)
        .bind(owner)
        .bind((!term.is_empty()).then(|| format!("%{term}%")))
        .bind(at)
        .bind(id)
        .bind(limit as i64 + 1)
        .persistent(*crate::database::PREPARE)
        .fetch_all(pool)
        .await
}

// Web uses the first query value, removes NULs and clips to 100 UTF-16
// units at a grapheme boundary. Leave clipping and scope errors to Bun.
async fn web_recipes(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let q = param(&params, "q").unwrap_or_default().replace('\0', "");
    if param(&params, "scope").unwrap_or("mine") != "mine" || q.encode_utf16().count() > 100 {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let mut rows = owner_page(&pool, &user.id, js_trim(&q), None, 200)
        .await
        .map_err(|e| ApiError::database(e, "Failed to list recipes"))?;
    rows.truncate(200);
    if rows.iter().any(|r| r.needs_image) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let items: Vec<_> = rows
        .iter()
        .map(|row| {
            let mut item = row.web_base(&user.id);
            let each = row.totals.per_serving(row.servings);
            item["totalMinutes"] = json!(row.minutes());
            item["perServing"] =
                json!({"caloriesKcal": each.calories_kcal, "proteinG": each.protein_grams});
            item
        })
        .collect();
    Ok(Json(json!({"recipes":items})).into_response())
}

#[derive(FromRow)]
struct Detail {
    #[sqlx(flatten)]
    recipe: Recipe,
    created_at: String,
    source_url: Option<String>,
    is_copy: bool,
    cooked_weight_g: Option<f64>,
    ingredients_weight_g: f64,
    steps: Value,
}

enum Access<T> {
    Owned(T),
    Missing,
    Handoff,
}

async fn owner_detail(pool: &PgPool, owner: &str, id: Uuid) -> Result<Access<Detail>, sqlx::Error> {
    let sql = format!(
        r#"SELECT {SUMMARY}, to_char(r.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,
                  r.source_url, r.copied_from_recipe_id IS NOT NULL AS is_copy,
                  r.cooked_weight_g::float8, r.ingredients_weight_g::float8, r.steps
           {OWNED} AND r.id = $2"#
    );
    let detail = sqlx::query_as::<_, Detail>(&sql)
        .bind(owner)
        .bind(id)
        .persistent(*crate::database::PREPARE)
        .fetch_optional(pool)
        .await?;
    let Some(detail) = detail else {
        // Only friends.ts can decide access to another person's shared recipe.
        let shared = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM recipes WHERE id = $1 AND visibility = 'followers')",
        )
        .bind(id)
        .persistent(*crate::database::PREPARE)
        .fetch_one(pool)
        .await?;
        return Ok(if shared {
            Access::Handoff
        } else {
            Access::Missing
        });
    };
    Ok(if detail.recipe.needs_image {
        Access::Handoff
    } else {
        Access::Owned(detail)
    })
}

impl Detail {
    fn dish(&self) -> Option<f64> {
        self.cooked_weight_g
            .or_else(|| (self.ingredients_weight_g > 0.0).then_some(self.ingredients_weight_g))
    }
}

// Recheck the owner on the ingredient query. Only an owner may see food
// references. Unmatched lines carry no food data or nutrition.
const MOBILE_LINES: &str = "SELECT jsonb_build_object(
            'id', i.id, 'text', i.text, 'amount', i.amount, 'amountMax', i.amount_max,
            'unit', i.unit, 'name', i.name, 'counted', counted,
            'grams', CASE WHEN counted THEN i.grams END,
            'gramsSource', CASE WHEN counted THEN i.grams_source END,
            'nutrients', CASE WHEN counted THEN jsonb_build_object(
                'caloriesKcal', coalesce(i.calories_kcal, 0), 'proteinGrams', coalesce(i.protein_g, 0),
                'carbsGrams', coalesce(i.carbs_g, 0), 'fatGrams', coalesce(i.fat_g, 0),
                'fiberGrams', coalesce(i.fiber_g, 0)) END,
            'foodId', CASE WHEN counted THEN i.food_id END,
            'foodName', CASE WHEN counted THEN coalesce(i.food_name, i.name) END)";

const WEB_LINES: &str = "SELECT jsonb_build_object(
            'id', i.id, 'position', i.position, 'text', i.text,
            'amount', i.amount, 'amountMax', i.amount_max, 'unit', i.unit,
            'name', i.name, 'matched', counted,
            'grams', CASE WHEN counted THEN i.grams END,
            'gramsSource', CASE WHEN counted THEN i.grams_source END,
            'macros', CASE WHEN counted THEN jsonb_build_object(
                'caloriesKcal', coalesce(i.calories_kcal, 0), 'proteinG', coalesce(i.protein_g, 0),
                'carbsG', coalesce(i.carbs_g, 0), 'fatG', coalesce(i.fat_g, 0),
                'fiberG', coalesce(i.fiber_g, 0)) END,
            'match', CASE WHEN counted THEN jsonb_build_object(
                'foodId', i.food_id, 'foodName', coalesce(i.food_name, i.name),
                'foodSource', i.food_source, 'per100g', i.per_100g,
                'grams', i.grams, 'gramsSource', coalesce(i.grams_source, 'manual')) END)";

#[cfg(feature = "native-auth")]
pub(crate) async fn prior_lines(
    pool: &PgPool,
    user: &str,
    id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    owner_ingredients(pool, user, id, WEB_LINES).await
}
async fn owner_ingredients(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
    projection: &'static str,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar::<_, Value>(&format!(
        "{projection} FROM recipe_ingredients i JOIN recipes r ON r.id = i.recipe_id
         CROSS JOIN LATERAL (SELECT i.matched AND i.per_100g IS NOT NULL
            AND i.per_100g <> 'null'::jsonb AND coalesce(i.grams, 0) > 0 AS counted) m
         WHERE r.user_id = $1 AND r.id = $2 ORDER BY i.position"
    ))
    .bind(owner)
    .bind(id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
}

async fn web_recipe(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let missing = || ApiError::not_found("Recipe not found");
    let failed = |e| ApiError::database(e, "Failed to load recipe");
    // The website accepts all hyphenated UUIDs, independent of version.
    let id = Uuid::try_parse(&raw)
        .ok()
        .filter(|_| raw.len() == 36)
        .ok_or_else(missing)?;
    let detail = match owner_detail(&pool, &user.id, id).await.map_err(failed)? {
        Access::Missing => return Err(missing()),
        Access::Handoff => return Ok(StatusCode::NO_CONTENT.into_response()),
        Access::Owned(detail) => detail,
    };
    let ingredients = owner_ingredients(&pool, &user.id, id, WEB_LINES)
        .await
        .map_err(failed)?;
    Ok(Json(json!({"recipe":web_detail(detail,&user.id,ingredients)})).into_response())
}

fn web_detail(detail: Detail, owner: &str, ingredients: Vec<Value>) -> Value {
    let unmatched = ingredients
        .iter()
        .filter(|line| line["matched"] == false)
        .count();
    let estimated = ingredients
        .iter()
        .filter(|line| line["gramsSource"] == "estimate")
        .count();
    let row = &detail.recipe;
    let dish = detail.dish();
    let mut item = row.web_base(owner);
    item["sourceUrl"] = json!(detail.source_url);
    item["prepMinutes"] = json!(row.prep_minutes);
    item["cookMinutes"] = json!(row.cook_minutes);
    item["cookedWeightG"] = json!(detail.cooked_weight_g);
    item["steps"] = if detail.steps.is_array() {
        detail.steps
    } else {
        json!([])
    };
    item["copied"] = json!(detail.is_copy);
    item["totals"] = row.totals.web();
    item["perServing"] = row.totals.per_serving(row.servings).web();
    item["ingredientsWeightG"] = json!(detail.ingredients_weight_g);
    item["dishWeightG"] = json!(dish);
    item["dishWeightIsEstimate"] = json!(detail.cooked_weight_g.is_none());
    item["servingGrams"] = json!(dish.map(|grams| per_serving(grams, row.servings)));
    item["unmatchedCount"] = json!(unmatched);
    item["estimatedCount"] = json!(estimated);
    item["ingredients"] = Value::Array(ingredients);
    item["createdAt"] = json!(detail.created_at);
    item
}

pub(crate) async fn recipe(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(&raw) else {
        return Ok(not_found("Recipe not found."));
    };
    let detail = match owner_detail(&pool, &user.id, id)
        .await
        .map_err(ApiError::mobile)?
    {
        Access::Missing => return Ok(not_found("Recipe not found.")),
        Access::Handoff => return Ok(StatusCode::NO_CONTENT.into_response()),
        Access::Owned(detail) => detail,
    };
    let ingredients = owner_ingredients(&pool, &user.id, id, MOBILE_LINES)
        .await
        .map_err(ApiError::mobile)?;
    Ok(Json(app_detail(detail, &user.id, ingredients)).into_response())
}
fn app_detail(detail: Detail, owner: &str, ingredients: Vec<Value>) -> Value {
    let row = &detail.recipe;
    let dish = detail.dish();
    let mut item = row.present(owner);
    item["createdAt"] = json!(detail.created_at);
    item["sourceUrl"] = json!(detail.source_url);
    item["isCopy"] = json!(detail.is_copy);
    item["prepMinutes"] = json!(row.prep_minutes);
    item["cookMinutes"] = json!(row.cook_minutes);
    item["nutrients"] = json!(row.totals);
    item["cookedWeightGrams"] = json!(detail.cooked_weight_g);
    item["dishGrams"] = json!(dish);
    item["dishGramsEstimated"] = json!(dish.is_some() && detail.cooked_weight_g.is_none());
    item["servingGrams"] = json!(dish.map(|grams| per_serving(grams, row.servings)));
    item["ingredients"] = Value::Array(ingredients);
    item["steps"] = if detail.steps.is_array() {
        detail.steps
    } else {
        json!([])
    };
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_require_all_five_numbers_and_compare_before_rounding() {
        let mut stored = json!({
            "caloriesKcal": 1800, "proteinG": 100, "carbsG": 190,
            "fatG": 70, "fiberG": 22, "extra": "not part of the response",
        });
        let current = Macros::targets(stored.clone()).unwrap();
        assert_eq!(
            json!(current),
            json!({
                "caloriesKcal": 1800.0, "proteinGrams": 100.0, "carbsGrams": 190.0,
                "fatGrams": 70.0, "fiberGrams": 22.0,
            })
        );
        stored["proteinG"] = json!(100.049);
        assert!(current.same_targets(&Macros::targets(stored.clone()).unwrap()));
        stored["proteinG"] = json!(100.051);
        assert!(!current.same_targets(&Macros::targets(stored.clone()).unwrap()));
        stored["proteinG"] = json!("100");
        assert!(Macros::targets(stored).is_none());
        assert!(Macros::targets(json!([1800, 100, 190, 70, 22])).is_none());
    }

    #[test]
    fn web_recipe_uses_editor_macro_names_and_partial_servings() {
        let macros = Macros {
            calories_kcal: 154.13,
            protein_grams: 4.56,
            carbs_grams: 25.12,
            fat_grams: 1.9,
            fiber_grams: 3.0,
        };
        assert_eq!(
            macros.per_serving(3).web(),
            json!({
                "caloriesKcal": 51.38, "proteinG": 1.52, "carbsG": 8.37,
                "fatG": 0.63, "fiberG": 1.0
            })
        );
    }

    #[test]
    fn per_serving_matches_javascript_binary_rounding() {
        assert_eq!(per_serving(2.01, 2), 1.0);
        assert_eq!(per_serving(2.25, 2), 1.13);
        assert_eq!(per_serving(230.75, 3), 76.92);
    }

    #[test]
    fn only_canonical_calendar_positions_resume_check_ins() {
        let id = "23549503-b648-4878-b46e-8a4eec499373";
        assert!(check_in_cursor(&encode_cursor(CHECK_INS, "2024-02-29", id)).is_some());
        for day in [
            "2026-02-29",
            "2026-2-01",
            "0099-01-01",
            "2026-01-01T00:00:00Z",
        ] {
            assert!(check_in_cursor(&encode_cursor(CHECK_INS, day, id)).is_none());
        }
        assert!(check_in_cursor(&encode_cursor(RECIPES, "2024-02-29", id)).is_none());
    }
}

// Direct web reads use the authenticated viewer from the session. The owner
// view enforces mutual friendship and both directions of blocking. Its rows
// alone never imply that a particular recipe is shared.
#[cfg(feature = "native-auth")]
pub(crate) mod direct {
    use super::*;

    async fn decision(
        pool: &PgPool,
        user: &str,
        id: Uuid,
        pending: bool,
    ) -> Result<CheckIn, ApiError> {
        let row = sqlx::query_as::<_, CheckIn>(
            r#"SELECT id, scheduled_for AS date, status, adherence_logged_days AS logged_days,
                  adherence_weigh_in_days AS weigh_in_days, previous_expenditure_kcal::float8,
                  new_expenditure_kcal::float8 AS expenditure_kcal, trend_weight_kg::float8,
                  previous_targets, proposed_targets, applied_targets,
                  to_char(decided_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS decided_at
             FROM nutrition_check_ins WHERE user_id = $1 AND id=$2 AND (status='pending')=$3"#,
        )
        .bind(user)
        .bind(id)
        .bind(pending)
        .persistent(*crate::database::PREPARE)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::database(e, "Failed to load check-in"))?;
        Ok(row)
    }
    pub(crate) async fn app_decision(
        pool: &PgPool,
        user: &str,
        id: Uuid,
        pending: bool,
    ) -> Result<Value, ApiError> {
        Ok(decision(pool, user, id, pending).await?.present())
    }
    pub(crate) async fn decided(pool: &PgPool, user: &str, id: Uuid) -> Result<Value, ApiError> {
        let row = decision(pool, user, id, false).await?;
        let targets = |v: Value| Macros::targets(v).map(|m| m.web());
        Ok(json!({
          "id":row.id,"scheduledFor":row.date,"status":row.status,"adherenceLoggedDays":row.logged_days,
          "adherenceWeighInDays":row.weigh_in_days,"previousExpenditureKcal":row.previous_expenditure_kcal,
          "newExpenditureKcal":row.expenditure_kcal,"trendWeightKg":row.trend_weight_kg,
          "previousTargets":targets(row.previous_targets),"proposedTargets":targets(row.proposed_targets),
          "appliedTargets":row.applied_targets.and_then(targets),"decidedAt":row.decided_at,
          "recommendHold":row.status!="accepted"
        }))
    }
    const DISPLAY: &str = "r.user_id, r.photo_file_id, r.photo_width, r.photo_height, v.image";
    const VISIBLE: &str = "FROM recipes r
        JOIN kamille_api_recipe_owners u ON u.id=r.user_id
        JOIN kamille_api_visible_recipe_owners v ON v.owner_id=r.user_id AND v.viewer_id=$1
        WHERE (r.user_id=$1 OR r.visibility='followers')";

    #[derive(FromRow)]
    struct Display {
        user_id: String,
        image: Option<String>,
        photo_file_id: Option<Uuid>,
        photo_width: Option<i32>,
        photo_height: Option<i32>,
    }

    impl Display {
        fn apply(&self, item: &mut Value, viewer: &str, recipe: Uuid) {
            item["isOwner"] = json!(viewer == self.user_id);
            item["owner"]["image"] = json!(self.image);
            if let Some(file) = self.photo_file_id {
                let url = format!("/api/recipes/{recipe}/photo?v={}", &file.to_string()[..8]);
                item["photo"] = json!({"url":url,"thumbUrl":format!("{url}&variant=medium"),
                    "width":self.photo_width,"height":self.photo_height});
            }
        }
    }

    #[derive(FromRow)]
    struct Summary {
        #[sqlx(flatten)]
        row: Recipe,
        #[sqlx(flatten)]
        display: Display,
    }

    pub(crate) async fn list(
        pool: &PgPool,
        viewer: &str,
        friends: bool,
        q: &str,
    ) -> Result<Vec<Value>, ApiError> {
        let term = js_trim(q).replace(['%', '_', '\\'], "");
        let rows = sqlx::query_as::<_, Summary>(&format!(
            "SELECT {SUMMARY},{DISPLAY} {VISIBLE}
               AND (r.user_id<>$1)=$2
               AND ($3::text IS NULL OR r.name ILIKE $3 OR r.description ILIKE $3)
             ORDER BY r.updated_at DESC,r.id LIMIT 200"
        ))
        .bind(viewer)
        .bind(friends)
        .bind((!term.is_empty()).then(|| format!("%{term}%")))
        .persistent(*crate::database::PREPARE)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::database(e, "Failed to list recipes"))?;
        Ok(rows
            .into_iter()
            .map(|Summary { row, display }| {
                let mut item = row.web_base(&display.user_id);
                display.apply(&mut item, viewer, row.id);
                let each = row.totals.per_serving(row.servings);
                item["totalMinutes"] = json!(row.minutes());
                item["perServing"] =
                    json!({"caloriesKcal":each.calories_kcal,"proteinG":each.protein_grams});
                item
            })
            .collect())
    }

    #[derive(FromRow)]
    struct Visible {
        #[sqlx(flatten)]
        detail: Detail,
        #[sqlx(flatten)]
        display: Display,
    }

    async fn visible(
        pool: &PgPool,
        viewer: &str,
        id: Uuid,
    ) -> Result<Option<Visible>, sqlx::Error> {
        sqlx::query_as::<_,Visible>(&format!(
            r#"SELECT {SUMMARY},{DISPLAY},to_char(r.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,
                  r.source_url,r.copied_from_recipe_id IS NOT NULL AS is_copy,
                  r.cooked_weight_g::float8,r.ingredients_weight_g::float8,r.steps
               {VISIBLE} AND r.id=$2"#))
            .bind(viewer).bind(id).persistent(*crate::database::PREPARE)
            .fetch_optional(pool).await
    }
    async fn decorate(
        writer: &crate::public::Writer,
        viewer: &str,
        rows: &mut [(Value, Display)],
    ) -> Result<(), ApiError> {
        let mut owners: Vec<_> = rows.iter().map(|(_, d)| d.user_id.clone()).collect();
        owners.sort_unstable();
        owners.dedup();
        let urls = crate::public::social::avatars(
            writer.0.as_ref().ok_or(ApiError::Mobile)?,
            viewer,
            &owners,
            false,
        )
        .await
        .map_err(|_| ApiError::Mobile)?;
        let mut avatars = std::collections::HashMap::new();
        for (owner, url) in urls {
            avatars.insert(
                owner,
                crate::public::app_nutrition::recipe_avatar(writer, viewer, &url).await,
            );
        }
        for (item, d) in rows {
            item["isMine"] = json!(d.user_id == viewer);
            item["owner"]["avatarUrl"] = json!(avatars.get(&d.user_id));
            if let Some(file) = d.photo_file_id {
                let (full, thumb) =
                    crate::public::app_nutrition::recipe_photo(writer, viewer, &d.user_id, file)
                        .await;
                item["photo"] = json!({"id":file,"url":full,"thumbnailUrl":thumb,"width":d.photo_width,"height":d.photo_height});
            }
        }
        Ok(())
    }
    pub(crate) async fn app_list(
        pool: &PgPool,
        writer: &crate::public::Writer,
        viewer: &str,
        params: &[(String, String)],
    ) -> Result<Response, ApiError> {
        let AppPage {
            limit,
            q,
            after,
            friends,
        } = match app_query(params) {
            Ok(v) => v,
            Err(e) => return Ok(e),
        };
        let term = q.replace(['%', '_', '\\'], "");
        let (at, id) = after.unzip();
        let mut rows=sqlx::query_as::<_,Summary>(&format!(
            "SELECT {SUMMARY},{DISPLAY} {VISIBLE}
              AND (r.user_id<>$1)=$2
              AND ($3::text IS NULL OR r.name ILIKE $3 OR r.description ILIKE $3)
              AND ($4::text IS NULL OR r.updated_at < $4::timestamp OR (r.updated_at=$4::timestamp AND r.id>$5::uuid))
              ORDER BY r.updated_at DESC,r.id LIMIT $6"))
            .bind(viewer).bind(friends).bind((!term.is_empty()).then(||format!("%{term}%"))).bind(at).bind(id)
            .bind(limit as i64+1).persistent(*crate::database::PREPARE).fetch_all(pool).await.map_err(ApiError::mobile)?;
        let next = (rows.len() > limit).then(|| {
            let last = &rows[limit - 1].row;
            encode_cursor(RECIPES, &last.position, &last.id.to_string())
        });
        rows.truncate(limit);
        let mut items: Vec<_> = rows
            .into_iter()
            .map(|Summary { row, display }| (row.present(&display.user_id), display))
            .collect();
        decorate(writer, viewer, &mut items).await?;
        let values: Vec<_> = items.into_iter().map(|(v, _)| v).collect();
        Ok(Json(json!({"items":values,"nextCursor":next})).into_response())
    }
    pub(crate) async fn app_recipe(
        pool: &PgPool,
        writer: &crate::public::Writer,
        viewer: &str,
        raw: &str,
    ) -> Result<Response, ApiError> {
        let missing = || not_found("Recipe not found.");
        let Some(id) = parse_uuid(raw) else {
            return Ok(missing());
        };
        let Some(Visible { detail, display }) =
            visible(pool, viewer, id).await.map_err(ApiError::mobile)?
        else {
            return Ok(missing());
        };
        let mut ingredients = owner_ingredients(pool, &display.user_id, id, MOBILE_LINES)
            .await
            .map_err(ApiError::mobile)?;
        if display.user_id != viewer {
            for line in &mut ingredients {
                line["foodId"] = Value::Null;
                line["foodName"] = Value::Null;
            }
        }
        let item = app_detail(detail, &display.user_id, ingredients);
        let mut single = [(item, display)];
        decorate(writer, viewer, &mut single).await?;
        let [(value, _)] = single;
        Ok(Json(value).into_response())
    }
    pub(crate) async fn read(pool: &PgPool, viewer: &str, id: Uuid) -> Result<Value, ApiError> {
        let failed = |e| ApiError::database(e, "Failed to load recipe");
        let Visible { detail, display } = visible(pool, viewer, id)
            .await
            .map_err(failed)?
            .ok_or_else(|| ApiError::not_found("Recipe not found"))?;
        let mut ingredients = owner_ingredients(pool, &display.user_id, id, WEB_LINES)
            .await
            .map_err(failed)?;
        if display.user_id != viewer {
            // The recipe's written lines and macros are shared. Food matches
            // (including IDs and snapshots of private foods) are owner-only.
            for line in &mut ingredients {
                if let Some(fields) = line.as_object_mut() {
                    fields.remove("match");
                }
            }
        }
        let mut item = web_detail(detail, &display.user_id, ingredients);
        display.apply(&mut item, viewer, id);
        Ok(item)
    }

    pub(crate) async fn image(
        pool: &PgPool,
        viewer: &str,
        id: Uuid,
    ) -> Result<(Uuid, String), ApiError> {
        sqlx::query_as::<_, (Uuid, String)>(&format!(
            "SELECT r.photo_file_id,r.user_id {VISIBLE} AND r.id=$2 AND r.photo_file_id IS NOT NULL"
        ))
        .bind(viewer)
        .bind(id)
        .persistent(*crate::database::PREPARE)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::database(e, "Failed to load recipe photo"))?
        .ok_or_else(|| ApiError::not_found("File not found"))
    }
}
