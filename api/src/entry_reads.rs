//! Web food log snapshots, editable serving choices and time-of-day suggestions.
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
};
use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Row, postgres::PgRow};
use uuid::Uuid;

use crate::{
    ApiError, User,
    nutrition::{FOOD_COLUMNS, Food, QuickAdd, Recent},
    pagination::param,
    parse_uuid,
    water::calendar_date,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/entries", get(entries))
        .route("/api/nutrition/entries/{id}", get(detail))
        .route("/api/nutrition/foods/usual", get(usual))
}

fn date(params: &[(String, String)]) -> Result<NaiveDate, ApiError> {
    calendar_date(params).ok_or(ApiError::Web(
        StatusCode::BAD_REQUEST,
        "date must be YYYY-MM-DD",
    ))
}

fn hour(params: &[(String, String)]) -> Option<i32> {
    let raw = param(params, "hour")?;
    let n = raw.parse::<i32>().ok()?;
    ((0..=23).contains(&n) && raw == n.to_string()).then_some(n)
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    id: Uuid,
    local_date: NaiveDate,
    logged_hour: i32,
    logged_minute: i32,
    entry_kind: String,
    food_id: Option<Uuid>,
    food_name: String,
    brand: Option<String>,
    serving_label: Option<String>,
    serving_quantity: f64,
    gram_weight: Option<f64>,
    calories_kcal: f64,
    protein_g: f64,
    carbs_g: f64,
    fat_g: f64,
    fiber_g: f64,
    volume_ml: Option<f64>,
}

#[derive(Serialize)]
struct Entries {
    entries: Vec<Entry>,
}

const SNAPSHOT:&str="SELECT e.id, e.local_date, e.logged_hour, e.logged_minute, e.entry_kind,
                f.id AS food_id, e.food_name, e.brand, e.serving_label, e.serving_quantity::float8,
                e.gram_weight::float8, e.calories_kcal::float8, e.protein_g::float8,
                e.carbs_g::float8, e.fat_g::float8, e.fiber_g::float8, e.volume_ml::float8
           FROM nutrition_log_entries e
           LEFT JOIN nutrition_foods f ON f.id = e.food_id AND (f.user_id IS NULL OR f.user_id = e.user_id)
          WHERE e.user_id = $1";

#[cfg(feature = "native-auth")]
pub(crate) async fn by_id(
    pool: &PgPool,
    user: &str,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Option<Value>>, ApiError> {
    #[derive(FromRow)]
    struct Record {
        #[sqlx(flatten)]
        entry: Entry,
        deleted: bool,
    }
    let projection =
        SNAPSHOT.replacen("SELECT ", "SELECT e.deleted_at IS NOT NULL AS deleted, ", 1);
    let rows = sqlx::query_as::<_, Record>(&format!("{projection} AND e.id=ANY($2)"))
        .bind(user)
        .bind(ids)
        .persistent(*crate::database::PREPARE)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::database(e, "Failed to load entries"))?;
    Ok(rows
        .into_iter()
        .map(|r| (r.entry.id, (!r.deleted).then(|| json!(r.entry))))
        .collect())
}

async fn entries(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Entries>, ApiError> {
    let entries = sqlx::query_as::<_, Entry>(&format!(
        "{SNAPSHOT} AND e.local_date = $2 AND e.deleted_at IS NULL
          ORDER BY e.logged_hour, e.logged_minute, e.sort_order, e.created_at, e.id"
    ))
    .bind(&user.id)
    .bind(date(&params)?)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to list nutrition entries"))?;
    Ok(Json(Entries { entries }))
}

async fn detail(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let missing = || ApiError::not_found("Entry not found");
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    // Keep the original recipe version, even after edits. A missing or
    // inaccessible food leaves the owner's entry intact with food: null.
    let food = sqlx::query(&format!(
        "SELECT {FOOD_COLUMNS}
           FROM nutrition_log_entries e
           LEFT JOIN nutrition_foods f ON f.id = e.food_id
               AND (f.user_id IS NULL OR f.user_id = e.user_id)
               AND (f.deleted_at IS NULL OR f.source = 'recipe')
          WHERE e.id = $1 AND e.user_id = $2 AND e.deleted_at IS NULL"
    ))
    .bind(id)
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .try_map(|row: PgRow| {
        row.try_get::<Option<Uuid>, _>("id")?
            .map(|_| Food::from_row(&row))
            .transpose()
    })
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load an entry's food"))?
    .ok_or_else(missing)?;
    let mut body = json!({ "food": food });
    if let Some(food) = body["food"].as_object_mut() {
        // Only the pickers include a remembered amount.
        food.remove("lastLogged");
    }
    Ok(Json(body))
}

#[derive(Serialize)]
struct Usual {
    items: Vec<Recent>,
}

async fn usual(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Usual>, ApiError> {
    let date = date(&params)?;
    let hour = hour(&params).ok_or(ApiError::Web(
        StatusCode::BAD_REQUEST,
        "hour must be from 0 to 23",
    ))?;
    // Resolve old recipe versions before grouping, as in foods/recents.
    // Hours are compared within each local day and never wrap at midnight.
    let rows = sqlx::query(&format!(
        "SELECT {FOOD_COLUMNS}, e.local_date, e.entry_kind, e.food_name, e.volume_ml::float8,
                e.calories_kcal::float8 AS quick_calories, e.protein_g::float8 AS quick_protein,
                e.carbs_g::float8 AS quick_carbs, e.fat_g::float8 AS quick_fat,
                e.fiber_g::float8 AS quick_fiber
           FROM nutrition_log_entries e
           LEFT JOIN nutrition_foods old ON old.id = e.food_id
               AND (old.user_id IS NULL OR old.user_id = e.user_id)
           LEFT JOIN nutrition_foods f ON f.id = CASE
               WHEN old.deleted_at IS NULL THEN old.id
               WHEN old.source = 'recipe' AND old.external_id <> '' THEN (
                   SELECT id FROM nutrition_foods
                    WHERE user_id = $1 AND source = 'recipe' AND external_id = old.external_id
                      AND deleted_at IS NULL
               ) END
          WHERE e.user_id = $1 AND e.deleted_at IS NULL
            AND e.local_date >= $2::date - 28 AND e.local_date < $2
            AND e.logged_hour BETWEEN $3::integer - 1 AND $3::integer + 1
            AND (e.entry_kind = 'quick_add' OR f.id IS NOT NULL)
          ORDER BY e.local_date DESC, e.created_at DESC, e.id DESC"
    ))
    .bind(&user.id)
    .bind(date)
    .bind(hour)
    .persistent(*crate::database::PREPARE)
    .try_map(|row: PgRow| {
        let item = if row.try_get::<&str, _>("entry_kind")? == "quick_add" {
            Recent::QuickAdd {
                quick_add: QuickAdd::from_row(&row)?,
            }
        } else {
            Recent::Food {
                food: Box::new(Food::from_row(&row)?),
            }
        };
        Ok((row.try_get::<NaiveDate, _>("local_date")?, item))
    })
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to list usual foods"))?;

    // First appearance supplies the amount and breaks ties between items
    // logged on the same number of distinct days.
    let mut positions = HashMap::new();
    let mut groups = Vec::new();
    for (day, item) in rows {
        let key = match &item {
            Recent::Food { food } => food.id.to_string(),
            Recent::QuickAdd { quick_add } => format!("quick:{}", quick_add.key()),
        };
        let pos = positions.entry(key).or_insert_with(|| {
            groups.push((item, HashSet::new()));
            groups.len() - 1
        });
        groups[*pos].1.insert(day);
    }
    groups.retain(|(_, days)| days.len() >= 3);
    groups.sort_by_key(|(_, days)| Reverse(days.len()));
    let items = groups.into_iter().take(5).map(|(item, _)| item).collect();
    Ok(Json(Usual { items }))
}

#[cfg(test)]
mod tests {
    use super::hour;

    #[test]
    fn hours_use_the_first_value_and_reject_padding_and_signs() {
        let parse = |s: &str| hour(&[("hour".into(), s.into()), ("hour".into(), "5".into())]);
        assert_eq!(hour(&[]), None);
        for n in 0..=23 {
            assert_eq!(parse(&n.to_string()), Some(n));
        }
        for s in ["", "00", "09", "24", "-0", "+1", " 2", "1.0", "２"] {
            assert_eq!(parse(s), None);
        }
    }
}
