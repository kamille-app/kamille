//! Resolve matches from the owner's stored ingredients or the food catalogue.
//! Never use nutrition facts, food names or ownership supplied by the app.
use super::*;
use crate::database::PREPARE;

fn bad() -> Response {
    invalid(true, "", "Invalid recipe.")
}
/// A food as the app names it.
pub(super) enum Named<'a> {
    Own(Uuid),
    /// The name of an outside database, and the number of the food there.
    Outside(&'a str, &'a str),
}
/// Nothing for text that can be no food.
pub(super) fn named(raw: &str) -> Option<Named<'_>> {
    if let Some(id) = parse_uuid(raw) {
        return Some(Named::Own(id));
    }
    let (source, key) = raw.split_once(':')?;
    (matches!(source, "usda" | "open_food_facts")
        && (1..=64).contains(&key.len())
        && key.bytes().all(|c| c.is_ascii_digit()))
    .then_some(Named::Outside(source, key))
}
async fn food(reader: &PgPool, writer: &PgPool, user: &str, raw: &str) -> Result<Value, Response> {
    let missing = || crate::not_found(FOOD);
    let id = match named(raw).ok_or_else(missing)? {
        Named::Own(id) => id,
        Named::Outside(source, key) => {
            let cached=sqlx::query_scalar::<_,Uuid>("SELECT id FROM nutrition_foods WHERE source=$1 AND external_id=$2 AND user_id IS NULL AND deleted_at IS NULL ORDER BY id LIMIT 1")
            .bind(source).bind(key).persistent(*PREPARE).fetch_optional(reader).await.map_err(lost)?;
            if let Some(id) = cached {
                id
            } else {
                providers::resolve(writer, user, source, key)
                    .await
                    .map_err(|e| lookup_error(e, false))?
            }
        }
    };
    sqlx::query_scalar::<_,Value>(
        "SELECT jsonb_build_object('foodId',id,'foodName',CASE WHEN nullif(brand,'') IS NULL THEN name ELSE name||' ('||brand||')' END,
        'foodSource',source,'per100g',jsonb_build_object('caloriesKcal',calories_kcal,'proteinG',protein_g,'carbsG',carbs_g,'fatG',fat_g,'fiberG',fiber_g))
        FROM nutrition_foods WHERE id=$1 AND (user_id IS NULL OR user_id=$2) AND (deleted_at IS NULL OR source='recipe')")
        .bind(id).bind(user).persistent(*PREPARE).fetch_optional(reader).await.map_err(lost)?.ok_or_else(missing)
}
pub(super) async fn save<const K: bool, const B: bool>(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    params: &Params,
    input: &AppInput<K, B>,
) -> Result<Value, Response> {
    let mut fields = input.fields.clone();
    let (key, hash) = input.receipt.as_ref().ok_or_else(failed)?;
    let mut result = json!({"key":key,"hash":hash});
    let before = if let Some(raw) = params.get("id") {
        let id = parse_uuid(raw).ok_or_else(|| crate::not_found(RECIPE))?;
        for k in [
            "description",
            "sourceUrl",
            "prepMinutes",
            "cookMinutes",
            "cookedWeightGrams",
        ] {
            if !fields.contains_key(k) {
                return Err(bad());
            }
        }
        result["updatedAt"] = fields.get("updatedAt").ok_or_else(bad)?.clone();
        fields.remove("visibility");
        crate::recipe_reads::prior_lines(reader, user, id)
            .await
            .map_err(lost)?
    } else {
        result["id"] = json!(fresh(fields.get("id").ok_or_else(bad)?).ok_or_else(bad)?);
        match fields.remove("visibility") {
            Some(v) if v == "friends" => {
                fields.insert("visibility".into(), json!("followers"));
            }
            Some(v) if v == "private" => {
                fields.insert("visibility".into(), v);
            }
            Some(v) if !v.is_null() => return Err(bad()),
            _ => {}
        }
        vec![]
    };
    let weight = fields.remove("cookedWeightGrams").unwrap_or_default();
    if !weight.is_null() && number(&weight, 0.01, 100000.).is_none() {
        return Err(bad());
    }
    fields.insert("cookedWeightG".into(), weight);
    let lines = fields
        .get_mut("ingredients")
        .and_then(Value::as_array_mut)
        .filter(|a| a.len() <= 100)
        .ok_or_else(bad)?;
    let mut resolved = HashMap::<String, Value>::new();
    for line in lines {
        if !line.is_object()
            || (params.contains_key("id")
                && ["foodId", "grams", "gramsSource"]
                    .iter()
                    .any(|k| line.get(*k).is_none()))
        {
            return Err(bad());
        }
        let old = before.iter().find(|l| {
            l["id"] == line["id"]
                && l["match"].is_object()
                && l["match"]["foodId"] == line["foodId"]
        });
        let mut facts = if line["grams"].is_null() && line["foodId"].is_null() {
            line["match"] = Value::Null;
            continue;
        } else if let Some(previous) = old {
            previous["match"].clone()
        } else {
            let raw = line["foodId"]
                .as_str()
                .ok_or_else(bad)?
                .to_ascii_lowercase();
            if !resolved.contains_key(&raw) {
                resolved.insert(raw.clone(), food(reader, writer, user, &raw).await?);
            }
            resolved[&raw].clone()
        };
        number(&line["grams"], 0.01, 50000.).ok_or_else(bad)?;
        facts["grams"] = line["grams"].clone();
        facts["gramsSource"] = if line["gramsSource"].is_null() {
            json!("manual")
        } else {
            line["gramsSource"].clone()
        };
        line["match"] = facts;
    }
    result["data"] = crate::public::nutrition_routes::recipes::draft(&fields).ok_or_else(bad)?;
    Ok(result)
}

/// Whether an edit that was refused puts the recipe into itself, also as an older version.
pub(super) async fn in_itself(
    reader: &PgPool,
    user: &str,
    params: &Params,
    fields: &Fields,
) -> Result<bool, Response> {
    let lines = fields.get("ingredients").and_then(Value::as_array);
    let foods: Vec<_> = lines
        .into_iter()
        .flatten()
        .filter_map(|line| parse_uuid(line["foodId"].as_str()?))
        .collect();
    let recipe = params.get("id").and_then(|id| parse_uuid(id));
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM nutrition_foods WHERE id=ANY($1) AND user_id=$2
         AND source='recipe' AND external_id=$3)",
    )
    .bind(foods)
    .bind(user)
    .bind(recipe.map(|id| id.to_string()))
    .persistent(*PREPARE)
    .fetch_one(reader)
    .await
    .map_err(|e| crate::ApiError::mobile(e).into_response())
}

pub(super) async fn files(
    reader: &PgPool,
    pool: &PgPool,
    user: &User,
    source: Uuid,
    new_id: Option<Uuid>,
    receipt: &(Uuid, String),
) -> Reply {
    let lines = if new_id.is_some() {
        Some(json!(
            crate::public::nutrition_routes::recipes::copy_lines(reader, &user.id, source)
                .await
                .map_err(|r| if r.status() == StatusCode::NOT_FOUND {
                    crate::not_found(RECIPE)
                } else if contract::busy(&r).is_some() {
                    r
                } else {
                    bad()
                })?
        ))
    } else {
        None
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_app_recipe_files($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(receipt.0)
    .bind(&receipt.1)
    .bind(source)
    .bind(new_id)
    .bind(lines)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await;
    let mut result = match result {
        Ok(r) => r,
        Err(e) => match e.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("K0002") => json!({"code":"idempotency_key_reused"}),
            Some("K0003") => json!({"code":"id_taken"}),
            Some("K0004") => json!({"code":"not_found"}),
            Some("22023") => json!({"code":"invalid"}),
            _ => return Err(crate::ApiError::mobile(e).into_response()),
        },
    };
    if result["code"] == "changed" {
        result = json!({"code":"version_conflict"});
    }
    if result.get("code").is_some() {
        return Ok((StatusCode::BAD_REQUEST, Json(result)).into_response());
    }
    if let Some(id) = new_id
        && let Some(key) = result["photoKey"].take().as_str()
        && crate::public::nutrition_routes::recipes::photo::copy(reader, pool, user, id, key)
            .await
            .is_err()
    {
        tracing::warn!("Could not copy app recipe photo");
    }
    result
        .as_object_mut()
        .ok_or_else(failed)?
        .remove("photoKey");
    Ok(Json(result).into_response())
}

pub(super) async fn photo<const K: bool, const B: bool>(
    reader: &PgPool,
    writer: &Writer,
    user: &User,
    action: &str,
    raw: &str,
    input: AppInput<K, B>,
) -> Reply {
    let (_, receipt) = photos::app::save(reader, writer, user, action, raw, input).await?;
    let response = crate::recipe_reads::direct::app_recipe(reader, writer, &user.id, raw)
        .await
        .into_response();
    Ok(photos::app::repeated(response, &receipt))
}
