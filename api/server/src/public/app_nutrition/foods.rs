//! Foods: the search, barcodes, a person's own foods, and pictures of products.
use super::{change::*, *};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(crate::mobile_custom_foods::routes())
        .route("/api/v1/nutrition/custom-foods", post(write::<true, true>))
        .route(
            "/api/v1/nutrition/custom-foods/{id}",
            put(write::<true, true>).delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/entries/{id}/picture-candidates",
            get(picture_candidates),
        )
        .route("/api/v1/nutrition/foods", get(search))
        .route("/api/v1/nutrition/foods/{id}", get(one))
        .route("/api/v1/nutrition/foods/barcode/{code}", get(barcode))
}

async fn write<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Response {
    answer(save(change).await)
}

async fn save<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Reply {
    let pool = change.pool()?;
    let fields = &change.input.fields;
    let method = change.input.method.clone();
    let data = match method {
        Method::POST => custom(fields, true),
        Method::PUT => custom(fields, false),
        _ => Some(json!({})),
    };
    let body = change.body(change.envelope(data), refused)?;
    let reply = crate::custom_food_write::write(
        State(pool),
        change.verified(),
        method.clone(),
        change.uri.clone(),
        body,
    )
    .await
    .into_response();
    if unexecuted(&reply) {
        return Err(refused());
    }
    let missing = if method == Method::POST { ENTRY } else { FOOD };
    let saved = saved(reply, || crate::not_found(missing)).await?;
    if let Some(done) = saved.empty() {
        return Ok(done);
    }
    if method == Method::DELETE {
        return Err(failed());
    }
    let id = saved.id()?.to_string();
    let food = crate::food_details::detail(State(change.reader), Extension(change.user), Path(id))
        .await
        .into_response();
    Ok(saved.show(food))
}

fn custom(fields: &Fields, create: bool) -> Option<Value> {
    if !create && (!fields.contains_key("brand") || !fields.contains_key("barcode")) {
        return None;
    }
    let name = text(fields.get("name")?, 200)?;
    let serving = fields.get("serving")?;
    let label = text(&serving["label"], 80)?;
    if name.is_empty() || label.is_empty() {
        return None;
    }
    let grams = (number(&serving["grams"], 0.01, 10000.)? * 100.).round() / 100.;
    let barcode = optional(fields.get("barcode").unwrap_or(&Value::Null), 14)?;
    if barcode
        .is_some_and(|s| !(8..=14).contains(&s.len()) || !s.bytes().all(|v| v.is_ascii_digit()))
    {
        return None;
    }
    let volume = match serving.get("volumeMl") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let ml = (number(v, 0.1, 5000.)? * 10.).round() / 10.;
            let fluid = (ml / grams * 100. * 100.).round() as i32;
            if !(1..=9_999_900).contains(&fluid) {
                return None;
            }
            Some(fluid)
        }
    };
    let mut data = json!({"name":name,"brand":optional(fields.get("brand").unwrap_or(&Value::Null),120)?,
        "barcode":barcode,"servingLabel":label,"servingGrams":grams,"fluidMlPer100g":volume,
        "keepVolume":!create&&serving.get("volumeMl").is_none()});
    if create {
        data["id"] = json!(fresh(fields.get("id")?)?)
    }
    let factor = match fields.get("nutrientsBasis")?.as_str()? {
        "per_serving" => 100. / grams,
        "per_100_grams" => 1.,
        _ => return None,
    };
    let nutrients = fields.get("nutrients")?;
    for (k, out) in MACROS {
        let raw = number(&nutrients[k], 0., 1_000_000.)?;
        let n = (raw * factor * 100.).round();
        let cap = if out == "caloriesKcal" { 1000. } else { 100. };
        if n > cap * 100. || fields.get("nutrientsBasis")? == "per_100_grams" && raw > cap {
            return None;
        }
        data[out] = json!(n as i32)
    }
    Some(data)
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

pub(super) fn lookup_error(mut err: Response, scan: bool) -> Response {
    if contract::busy(&err).is_some() {
        return Contract::App.busy(Repeat::Safe);
    }
    if err.status() == StatusCode::TOO_MANY_REQUESTS {
        let mut r=(err.status(),Json(json!({"error":{"code":"rate_limited","message":"Too many requests. Try again later."}}))).into_response();
        if let Some(wait) = err.headers_mut().remove("retry-after") {
            r.headers_mut().insert("retry-after", wait);
        }
        return r;
    }
    if scan
        && matches!(
            err.status(),
            StatusCode::NOT_FOUND | StatusCode::SERVICE_UNAVAILABLE
        )
    {
        return crate::not_found("Food not found.");
    }
    Contract::App.error(err.status())
}

async fn provider_detail(reader: State<PgPool>, user: Extension<User>, raw: String) -> Response {
    let response = crate::food_details::detail(reader.clone(), user.clone(), Path(raw.clone()))
        .await
        .into_response();
    if response.status() != StatusCode::NO_CONTENT {
        return response;
    }
    let Some((source, key)) = raw.split_once(':') else {
        return crate::not_found("Food not found.");
    };
    let cached=sqlx::query_scalar::<_,Uuid>("SELECT id FROM nutrition_foods WHERE source=$1 AND external_id=$2 AND user_id IS NULL AND deleted_at IS NULL ORDER BY id LIMIT 1")
       .bind(source).bind(key).persistent(*crate::database::PREPARE).fetch_optional(&reader.0).await;
    match cached {
        Ok(Some(id)) => crate::food_details::detail(reader, user, Path(id.to_string()))
            .await
            .into_response(),
        Ok(None) => match providers::lookup(&user.id, source, key).await {
            Ok(v) => food(&v)
                .map(Json)
                .map(IntoResponse::into_response)
                .unwrap_or_else(failed),
            Err(e) => lookup_error(e, false),
        },
        Err(e) => crate::ApiError::mobile(e).into_response(),
    }
}

async fn one(
    reader: State<PgPool>,
    user: Extension<User>,
    Path(id): Path<String>,
    _: AppInput<false, false>,
) -> Response {
    provider_detail(reader, user, id).await
}

async fn barcode(
    reader: State<PgPool>,
    Extension(writer): Extension<Writer>,
    user: Extension<User>,
    Path(code): Path<String>,
    _: AppInput<false, false>,
) -> Response {
    let stored = crate::food_lookup::mobile(reader.clone(), user.clone(), Path(code.clone()))
        .await
        .into_response();
    if stored.status() != StatusCode::NO_CONTENT {
        return stored;
    }
    let Some(db) = writer.0 else { return paused() };
    match providers::scan_provider(&db, &user.id, &code).await {
        Ok(id) => crate::food_details::detail(reader, user, Path(id.to_string()))
            .await
            .into_response(),
        Err(err) => lookup_error(err, true),
    }
}

#[derive(serde::Serialize)]
struct Servings<'a>(#[serde(serialize_with = "crate::mobile_nutrition::servings")] &'a Value);

pub(in crate::public) fn food(v: &Value) -> Option<Value> {
    let id = if let Some(id) = v["id"].as_str() {
        id.to_owned()
    } else {
        let digits = v["externalId"].as_str()?;
        let source = v["source"].as_str()?;
        if !matches!(source, "usda" | "open_food_facts")
            || !(1..=64).contains(&digits.len())
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        format!("{source}:{digits}")
    };
    Some(
        json!({"id":id,"name":v["name"],"brand":v["brand"],"source":v["source"],"barcode":v["barcode"],
        "recipeId":(v["source"]=="recipe").then_some(&v["externalId"]),
        "nutrientsPer100Grams":crate::nutrition_macros::nutrients(v),
        "fluidMlPer100Grams":v["fluidMlPer100g"], "servings":Servings(&v["servings"])}),
    )
}

async fn search(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Query(query): Query<Vec<(String, String)>>,
) -> Reply {
    let q = js_trim(param(&query, "q").unwrap_or_default());
    if q.contains('\0') || q.encode_utf16().count() > 100 {
        return Err(invalid(true, "q", "q must be at most 100 characters"));
    }
    if q.encode_utf16().count() < 2 {
        return Err(invalid(true, "q", "q must be at least 2 characters"));
    }
    let (found, sources) = providers::find(reader, user, q)
        .await
        .map_err(unless_busy)?;
    let items: Vec<_> = found.iter().filter_map(food).collect();
    Ok(Json(json!({"items":items,"nextCursor":null,"sources":sources})).into_response())
}

async fn picture_candidates(
    reader: State<PgPool>,
    Extension(writer): Extension<Writer>,
    user: Extension<User>,
    Path(id): Path<String>,
    Query(query): Query<Vec<(String, String)>>,
    _: AppInput<false, false>,
) -> Response {
    candidates(reader, writer, user, Some(&id), query)
        .await
        .unwrap_or_else(|r| r)
}

async fn candidates(
    reader: State<PgPool>,
    writer: Writer,
    user: Extension<User>,
    id: Option<&str>,
    query: Vec<(String, String)>,
) -> Reply {
    let q = js_trim(param(&query, "q").unwrap_or_default());
    if !(2..=100).contains(&q.encode_utf16().count()) || q.contains('\0') {
        return Err(invalid(true, "q", "q must be between 2 and 100 characters"));
    }
    let missing = || crate::not_found("Entry not found.");
    let id = id.and_then(parse_uuid).ok_or_else(missing)?;
    let row=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('foodName',food_name,'brand',brand) FROM nutrition_log_entries WHERE id=$1 AND user_id=$2 AND deleted_at IS NULL")
        .bind(id).bind(&user.id).persistent(*crate::database::PREPARE).fetch_optional(&reader.0).await.map_err(|e|crate::ApiError::mobile(e).into_response())?.ok_or_else(missing)?;
    let key = crate::public::nutrition_routes::food_names::view(&row).key;
    let reply = providers::pictures::search(
        reader,
        Extension(writer),
        user,
        Query(vec![("q".into(), q.into()), ("key".into(), key)]),
    )
    .await
    .map_err(|r| {
        if r.status() == StatusCode::NOT_FOUND {
            missing()
        } else {
            lookup_error(r, false)
        }
    })?;
    let bytes = axum::body::to_bytes(reply.into_body(), 1024 * 1024)
        .await
        .map_err(|_| failed())?;
    let result: Value = serde_json::from_slice(&bytes).map_err(|_| failed())?;
    let items:Vec<_>=result["candidates"].as_array().ok_or_else(failed)?.iter().map(|p|json!({
        "productCode":p["code"],"name":p["name"],"brand":p["brand"],"imageUrl":p["imageUrl"],"productUrl":p["productUrl"],"likely":p["likely"]
    })).collect();
    Ok(Json(json!({"items":items,"nextCursor":null})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_food_omits_private_provider_fields_and_unresolvable_ids() {
        let mut row = json!({"source":"usda","externalId":"1234","proteinG":3,"secret":"filtered",
            "servings":[{"label":"Cup","gramWeight":200},{"label":"cup","gramWeight":222}]});
        let result = food(&row).unwrap();
        assert_eq!(result["id"], "usda:1234");
        assert_eq!(result["nutrientsPer100Grams"]["proteinGrams"], 3);
        assert!(result.get("secret").is_none());
        assert_eq!(result["servings"].as_array().unwrap().len(), 2);
        assert_eq!(result["servings"][1]["label"], "100 g");
        row["externalId"] = json!("123/4");
        assert!(food(&row).is_none());
    }
    #[test]
    fn custom_food_retains_volume_for_older_clients() {
        let mut sent = json!({"name":" Tea ","brand":null,"barcode":null,"nutrientsBasis":"per_serving",
            "serving":{"label":"Cup","grams":200},"nutrients":{"caloriesKcal":12.5,"carbsGrams":1.5,"fatGrams":0,"proteinGrams":0,"fiberGrams":0}});
        let data = custom(sent.as_object().unwrap(), false).unwrap();
        assert_eq!(data["caloriesKcal"], 625);
        assert_eq!(data["keepVolume"], true);
        sent["serving"]["volumeMl"] = Value::Null;
        assert_eq!(
            custom(sent.as_object().unwrap(), false).unwrap()["keepVolume"],
            false
        );
    }
}
