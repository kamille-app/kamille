pub(in crate::public) mod import;
pub(in crate::public) mod ingredient;
pub(in crate::public) mod suggestion;
use super::*;
use crate::{pagination::param, recipe_reads::direct};
use axum::extract::Query;
use kamille_platform::files;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/recipes/sharing", put(sharing))
        .route("/api/recipes/import", post(import::preview))
        .route("/api/recipes/match", post(suggestion::suggest))
        .route("/api/recipes", get(list).post(write))
        .route(
            "/api/recipes/{id}",
            get(read).patch(write).put(write).delete(remove),
        )
        .route("/api/recipes/{id}/copy", post(copy))
        .route("/api/recipes/{id}/log", post(write))
        .route("/api/recipes/{id}/photo", get(image).put(reload))
        .route("/api/nutrition/food-pictures/own", put(reload))
}

async fn reload() -> impl IntoResponse {
    (
        StatusCode::GONE,
        Json(
            json!({"error":"Kamille was updated. Reload the page, then add the photo again.","code":"reload"}),
        ),
    )
}

async fn list(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Web {
    let friends = match param(&params, "scope").unwrap_or("mine") {
        "mine" => false,
        "friends" => true,
        _ => return Err(invalid(false, "scope", "Expected mine or friends")),
    };
    let q = param(&params, "q").unwrap_or_default().replace('\0', "");
    let recipes = direct::list(&pool, &user.id, friends, super::day::names::cut(&q, 100))
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(Json(json!({"recipes":recipes})).into_response())
}

async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let id = parse_uuid(&raw).ok_or_else(|| ApiError::not_found("Recipe not found"))?;
    let recipe = direct::read(&pool, &user.id, id).await?;
    Ok(Json(json!({"recipe":recipe})))
}

async fn image(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let id = parse_uuid(&raw).ok_or_else(|| ApiError::not_found("File not found"))?;
    let (file, owner) = direct::image(&pool, &user.id, id).await?;
    let variant = param(&params, "variant");
    let link = files::link(
        writer.0.as_ref(),
        Some(&owner),
        file,
        variant,
        owner != user.id,
    );
    link.await?.redirect()
}

/// Why a recipe cannot be logged, and why it cannot be saved, for every client.
pub(in crate::public) const AMOUNT: &str = "Check the amount and the recipe's weight.";
pub(in crate::public) const ITSELF: &str = "A recipe can't be its own ingredient.";
const MISSING: &str = "Recipe not found";

fn text(v: &Value, max: usize) -> Option<&str> {
    let value = js_trim(v.as_str()?);
    (!value.is_empty() && value.encode_utf16().count() <= max).then_some(value)
}

fn optional<'a>(fields: &'a Fields, key: &str, max: usize) -> Option<Option<&'a str>> {
    if fields.get(key).is_none_or(Value::is_null) {
        return Some(None);
    }
    let v = optional_text(fields, key, max)?;
    Some((!v.is_empty()).then_some(v))
}

fn matched(value: &Value) -> Option<Value> {
    if value.is_null() {
        return Some(Value::Null);
    }
    let macros = value.get("per100g")?.as_object()?;
    let mut facts = json!({});
    for name in ["caloriesKcal", "proteinG", "carbsG", "fatG", "fiberG"] {
        facts[name] = macros.get(name)?.clone();
    }
    Some(
        json!({"foodId":value.get("foodId")?,"foodName":text(value.get("foodName")?,200)?,
        "foodSource":value.get("foodSource")?,"per100g":facts,"grams":value.get("grams")?,"gramsSource":value.get("gramsSource")?}),
    )
}

pub(in crate::public) fn draft(fields: &Fields) -> Option<Value> {
    let description = optional(fields, "description", 300)?;
    let source = optional(fields, "sourceUrl", 2000)?;
    if let Some(raw) = source {
        let url = reqwest::Url::parse(raw).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
    }
    let steps = fields.get("steps")?.as_array()?;
    let ingredients = fields.get("ingredients")?.as_array()?;
    if steps.len() > 100
        || ingredients.len() > 100
        || fields.get("visibility").is_some_and(Value::is_null)
    {
        return None;
    }
    let steps = steps
        .iter()
        .map(|s| text(s, 4000))
        .collect::<Option<Vec<_>>>()?;
    let ingredients = ingredients
        .iter()
        .map(|item| {
            let line = text(item.get("text")?, 300)?;
            let m = matched(item.get("match")?)?;
            ingredient::parse(line, m)
        })
        .collect::<Option<Vec<_>>>()?;
    let mut body = json!({"name":text(fields.get("name")?,200)?,"description":description,
        "sourceUrl":source,"servings":integer(fields,"servings",100)?,"steps":steps,
        "ingredients":ingredients,"visibility":fields.get("visibility"),"cookedWeightG":fields.get("cookedWeightG")});
    for key in ["prepMinutes", "cookMinutes"] {
        body[key] = if fields.get(key).is_none_or(Value::is_null) {
            Value::Null
        } else {
            json!(integer(fields, key, 10080)?)
        };
    }
    Some(body)
}

async fn write(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    method: Method,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let log = uri.path().ends_with("/log");
    let new = method == Method::POST;
    if uri.path() != "/api/recipes" && uri.path().split('/').nth(3).and_then(parse_uuid).is_none() {
        return Err(missing(MISSING));
    }
    let data = if log {
        let minute = if fields.contains_key("loggedMinute") {
            integer(&fields, "loggedMinute", 59).ok_or_else(bad)?
        } else {
            0
        };
        json!({"unit":fields.get("unit"),"amount":fields.get("amount"),"localDate":fields.get("localDate"),
           "loggedHour":integer(&fields,"loggedHour",23),"loggedMinute":minute})
    } else if method == Method::PATCH {
        json!({"visibility":fields.get("visibility")})
    } else {
        draft(&fields).ok_or_else(bad)?
    };
    let response = crate::recipe_editor::write(
        writer(pool)?,
        operation(&user),
        method,
        uri,
        data.to_string().into(),
    )
    .await;
    if response.status() == StatusCode::NO_CONTENT {
        return Err(
            ApiError::Web(StatusCode::BAD_REQUEST, if log { AMOUNT } else { ITSELF })
                .into_response(),
        );
    }
    let reply = result(response, MISSING).await?;
    let id = reply["id"]
        .as_str()
        .and_then(parse_uuid)
        .ok_or_else(failed)?;
    if log {
        let entry = crate::entry_reads::by_id(&reader, &user.id, &[id])
            .await
            .map_err(check_first)?
            .remove(&id)
            .flatten()
            .filter(|e| e["entryKind"] == "food")
            .ok_or_else(failed)?;
        Ok((StatusCode::CREATED, Json(json!({"entry":entry}))).into_response())
    } else {
        saved(&reader, &user, id, new).await
    }
}

async fn saved(pool: &PgPool, user: &User, id: Uuid, new: bool) -> Web {
    let recipe =
        direct::read(pool, &user.id, id)
            .await
            .map_err(if new { check_first } else { safe })?;
    if recipe["isOwner"] != true {
        return Err(failed());
    }
    let status = if new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(json!({"recipe":recipe}))).into_response())
}
pub(in crate::public) async fn copy_lines(
    reader: &PgPool,
    user: &str,
    source: Uuid,
) -> Result<Vec<Value>, Response> {
    let recipe = direct::read(reader, user, source).await.map_err(safe)?;
    let lines = recipe["ingredients"]
        .as_array()
        .ok_or_else(failed)?
        .iter()
        .map(|i| {
            let text = i["text"].as_str()?;
            let parsed = ingredient::parse(text, Value::Null)?;
            Some(json!({"text":text,"grams":parsed["writtenGrams"]}))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(bad)?;
    Ok(lines)
}
async fn copy(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    uri: Uri,
) -> Web {
    let source = parse_uuid(&raw).ok_or_else(|| missing(MISSING))?;
    let response = crate::recipe_editor::write(
        writer(pool.clone())?,
        operation(&user),
        Method::POST,
        uri,
        "{}".into(),
    )
    .await;
    if response.status() == StatusCode::NO_CONTENT {
        // Mixed lines must be weighed again. Never carry a friend's private
        // food match across the account boundary, even on an old recipe.
        let lines = copy_lines(&reader, &user.id, source).await?;
        let State(writer) = writer(pool)?;
        let reply =
            sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_copy_recipe($1,$2,$3,$4)")
                .bind(&user.id)
                .bind(Uuid::new_v4())
                .bind(source)
                .bind(json!(lines))
                .persistent(*crate::database::PREPARE)
                .fetch_one(&writer)
                .await
                .map_err(|e| safe(ApiError::database(e, "Failed to copy recipe")))?;
        if reply["code"] == "not_found" {
            return Err(missing(MISSING));
        }
        if reply["code"] == "changed" {
            return Err(
                ApiError::Web(StatusCode::CONFLICT, "Recipe changed. Open it again.")
                    .into_response(),
            );
        }
        let id = reply["id"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(failed)?;
        // A photo copy is best effort. As in the existing web API, a failure
        // here leaves the already-created recipe intact, without a photo.
        if let Some(key) = reply["photoKey"].as_str()
            && photos::copy_recipe(&reader, &writer, &user, id, key)
                .await
                .is_err()
        {
            tracing::warn!("Could not copy recipe photo");
        }
        return saved(&reader, &user, id, true).await;
    }
    let reply = result(response, MISSING).await?;
    let id = reply["id"]
        .as_str()
        .and_then(parse_uuid)
        .ok_or_else(failed)?;
    saved(&reader, &user, id, true).await
}
async fn remove(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    uri: Uri,
) -> Web {
    let id = parse_uuid(&raw).ok_or_else(|| missing(MISSING))?;
    let response = crate::recipe_delete_mutations::write(
        writer(pool.clone())?,
        operation(&user),
        uri,
        command(json!({})),
    )
    .await;
    if response.status() == StatusCode::NO_CONTENT {
        return photos::delete_recipe(writer(pool)?.0, &user.id, id).await;
    }
    if result(response, MISSING).await?["id"] != id.to_string() {
        return Err(failed());
    }
    Ok(Json(json!({"success":true,"erasingFiles":0})).into_response())
}

async fn sharing(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let apply = match fields.get("applyToExisting") {
        Some(v) => v.as_bool().ok_or_else(bad)?,
        None => false,
    };
    let data = json!({"domain":"recipes","defaultVisibility":fields.get("defaultVisibility"),"applyToExisting":apply});
    let _ = crate::sharing_mutations::write(writer(pool)?, operation(&user), command(data))
        .await
        .map_err(|e| error(e, "Recipe sharing not found"))?;
    let sharing = crate::recipe_sharing::sharing_of(&reader, &user.id)
        .await
        .map_err(|e| safe(ApiError::database(e, "Failed to load recipe sharing")))?;
    Ok(Json(json!({"sharing":sharing})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::RETRY_AFTER;

    /// The recipe is saved, and the database is busy when it is read again.
    #[tokio::test]
    async fn only_a_change_that_is_safe_to_repeat_asks_for_it() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(20))
            .connect_lazy("postgres://127.0.0.1:1/offline")
            .unwrap();
        let user = User { id: "me".into() };
        for (new, again) in [(true, false), (false, true)] {
            let answer = saved(&pool, &user, Uuid::new_v4(), new).await.unwrap_err();
            assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(answer.headers().contains_key(RETRY_AFTER), again);
        }
    }
}
