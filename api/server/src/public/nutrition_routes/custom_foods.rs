//! The foods that a person describes.
use super::*;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/foods/custom", post(custom_food))
        .route(
            "/api/nutrition/foods/custom/{id}",
            patch(custom_food).delete(delete_food),
        )
}

const FOOD_MISSING: &str = "Custom food not found";

async fn delete_food(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Path(id): Path<String>,
) -> Web {
    parse_uuid(&id).ok_or_else(|| missing(FOOD_MISSING))?;
    let reply = crate::custom_food_write::write(
        writer(pool)?,
        operation(&user),
        Method::DELETE,
        uri,
        command(json!({})),
    )
    .await
    .map_err(|e| error(e, FOOD_MISSING))?;
    Ok(reply.into_response())
}

// Clients send decimal amounts for a serving or 100g. Only the restricted
// writer accepts fixed-point hundredths and a keepVolume flag.
fn food(fields: &Fields) -> Option<(Value, Value)> {
    let grams = number(fields, "servingGrams", 0.01, 10000.)?;
    let factor = match fields.get("basis")?.as_str()? {
        "per_100g" => 1.,
        "per_serving" => 100. / grams,
        _ => return None,
    };
    let label = optional_text(fields, "servingLabel", 80)?;
    let name = optional_text(fields, "name", 200)?;
    let brand = optional_text(fields, "brand", 120)?;
    let barcode = match fields.get("barcode") {
        None | Some(Value::Null) => "",
        Some(v) => v.as_str()?,
    };
    let fluid = match fields.get("servingVolumeMl") {
        None | Some(Value::Null) => None,
        Some(_) => Some(
            (number(fields, "servingVolumeMl", 0., 5000.)? / grams * 100. * 100.).round() as i32,
        ),
    };
    let mut data = json!({
        "name":name,"brand":(!brand.is_empty()).then_some(brand),
        "barcode":(!barcode.is_empty()).then_some(barcode),
        "fluidMlPer100g":fluid,"servingLabel":label,"servingGrams":grams,"keepVolume":false,
    });
    let mut servings = vec![json!({"label":label,"gramWeight":grams,"isDefault":true})];
    if (grams - 100.).abs() >= 0.01 {
        servings.push(json!({"label":"100 g","gramWeight":100,"isDefault":false}));
    }
    let mut view = json!({"source":"custom","externalId":null,"extraNutrients":null,
        "name":name,"brand":data["brand"],"barcode":data["barcode"],"servings":servings,
        "fluidMlPer100g":fluid.map(|n|f64::from(n)/100.)});
    for key in ["caloriesKcal", "proteinG", "carbsG", "fatG", "fiberG"] {
        let max = if key == "caloriesKcal" { 1000. } else { 100. };
        let amount = (number(fields, key, 0., max)? * factor * 100.).round() as i32;
        data[key] = json!(amount);
        view[key] = json!(f64::from(amount) / 100.);
    }
    Some((data, view))
}

async fn custom_food(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    method: Method,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let create = method == Method::POST;
    if !create && uri.path().rsplit('/').next().and_then(parse_uuid).is_none() {
        return Err(missing(FOOD_MISSING));
    }
    let (data, mut view) = food(&fields).ok_or_else(bad)?;
    let Json(saved) = crate::custom_food_write::write(
        writer(pool)?,
        operation(&user),
        method,
        uri,
        command(data),
    )
    .await
    .map_err(|e| error(e, FOOD_MISSING))?;
    let id = saved["id"]
        .as_str()
        .and_then(parse_uuid)
        .ok_or_else(failed)?;
    view["id"] = json!(id);
    Ok((
        if create {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(json!({"food":view})),
    )
        .into_response())
}
