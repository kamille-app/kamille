//! Website and mobile recipe reads with viewer-scoped sharing.
use axum::{
    Json,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, js_trim, not_found,
    nutrition_macros::{Macros, per_serving},
    pagination::{cursor_issue, decode_cursor, encode_cursor, invalid, limit, param},
    parse_uuid,
    public::Writer,
};
use kamille_platform::files;

const RECIPES: &str = "recipes";

const SUMMARY: &str = r#"r.id, r.name, r.description, r.servings, r.visibility,
    r.prep_minutes, r.cook_minutes, r.total_calories_kcal::float8 AS calories_kcal,
    r.total_protein_g::float8 AS protein_grams, r.total_carbs_g::float8 AS carbs_grams,
    r.total_fat_g::float8 AS fat_grams, r.total_fiber_g::float8 AS fiber_grams,
    to_char(r.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS updated_at,
    to_char(r.updated_at, 'YYYY-MM-DD HH24:MI:SS.US') AS position,
    u.username, u.name AS owner_name, u.first_name, u.last_name"#;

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
        issues.push(cursor_issue());
    }
    let scope = param(params, "scope").unwrap_or("mine");
    if !matches!(scope, "mine" | "friends") {
        issues.push(json!({"path":"scope","message":"scope must be one of mine, friends"}));
    }
    let q = js_trim(param(params, "q").unwrap_or(""));
    if q.encode_utf16().count() > 100 || q.contains('\0') {
        issues.push(json!({"path":"q","message":"q must be at most 100 characters"}));
    }
    if !issues.is_empty() {
        return Err(invalid(issues));
    }
    Ok(AppPage {
        limit,
        q,
        after,
        friends: scope == "friends",
    })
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

/// Where the photo of a recipe is, in full and small.
pub(crate) async fn recipe_photo(
    writer: &Writer,
    viewer: &str,
    owner: &str,
    file: Uuid,
) -> (Option<String>, Option<String>) {
    let url = |variant| async move {
        let link = files::link(
            writer.0.as_ref(),
            Some(owner),
            file,
            variant,
            owner != viewer,
        );
        files::shown(link.await)
    };
    tokio::join!(url(None), url(Some("medium")))
}

// Direct web reads use the authenticated viewer from the session. The owner
// view enforces mutual friendship and both directions of blocking. Its rows
// alone never imply that a particular recipe is shared.
pub(crate) mod direct {
    use super::*;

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
        writer: &Writer,
        viewer: &str,
        rows: &mut [(Value, Display)],
    ) -> Result<(), ApiError> {
        let mut owners: Vec<_> = rows.iter().map(|(_, d)| d.user_id.clone()).collect();
        owners.sort_unstable();
        owners.dedup();
        // A server that may not save can not ask for a picture either.
        let urls = match writer.0.as_ref() {
            Some(writer) => crate::public::social::avatars(writer, viewer, &owners, false)
                .await
                .map_err(|e| match e {
                    ApiError::Waited(_) => ApiError::Waited(None),
                    _ => ApiError::Mobile,
                })?,
            None => Default::default(),
        };
        let mut avatars = std::collections::HashMap::new();
        for (owner, url) in urls {
            avatars.insert(
                owner,
                kamille_platform::files::avatar(writer.0.as_ref(), viewer, &url).await,
            );
        }
        for (item, d) in rows {
            item["isMine"] = json!(d.user_id == viewer);
            item["owner"]["avatarUrl"] = json!(avatars.get(&d.user_id));
            if let Some(file) = d.photo_file_id {
                let (full, thumb) = recipe_photo(writer, viewer, &d.user_id, file).await;
                item["photo"] = json!({"id":file,"url":full,"thumbnailUrl":thumb,"width":d.photo_width,"height":d.photo_height});
            }
        }
        Ok(())
    }
    pub(crate) async fn app_list(
        pool: &PgPool,
        writer: &Writer,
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
        writer: &Writer,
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
