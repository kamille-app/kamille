//! Never replay a dispatched mutation on a different implementation unless
//! PostgreSQL has explicitly confirmed that no change was made.
mod entries;
mod recipes;
use super::*;
use crate::public::nutrition_routes::{
    photos,
    recipes::{AMOUNT, ITSELF},
};
use crate::write_auth::VerifiedWrite;
use axum::body::{Bytes, to_bytes};
use axum::http::HeaderValue;

type Fields = serde_json::Map<String, Value>;
const ENTRY: &str = "Entry not found.";
const FOOD: &str = "Food not found.";
const RECIPE: &str = "Recipe not found.";
const WATER: &str = "Water log not found.";

fn action(path: &str, method: &Method) -> Option<&'static str> {
    Some(match (path.strip_prefix("/api/v1/nutrition/")?, method) {
        ("days/{date}", &Method::PATCH) => "nutrition.patchDay",
        ("water", &Method::POST) => "nutrition.postWater",
        ("water/{id}", &Method::DELETE) => "nutrition.removeWater",
        ("water/{id}/restore", &Method::POST) => "nutrition.undoRemoveWater",
        ("fluid-goal", &Method::PUT) => "nutrition.putFluidGoal",
        ("custom-foods", &Method::POST) => "nutrition.postCustomFood",
        ("custom-foods/{id}", &Method::PUT) => "nutrition.putCustomFood",
        ("custom-foods/{id}", &Method::DELETE) => "nutrition.removeCustomFood",
        ("entries", &Method::POST) => "nutrition.postEntry",
        ("entries/copy", &Method::POST) => "nutrition.postEntryCopies",
        ("entries/{id}", &Method::PATCH) => "nutrition.patchEntry",
        ("entries/{id}", &Method::DELETE) => "nutrition.deleteEntry",
        ("entries/{id}/restore", &Method::POST) => "nutrition.restoreEntry",
        ("entries/{id}/picture-uploads", &Method::POST) => "nutrition.postFoodPictureUpload",
        ("entries/{id}/picture", &Method::PUT) => "nutrition.putFoodPicture",
        ("entries/{id}/picture", &Method::DELETE) => "nutrition.deleteFoodPicture",
        ("photo-uploads", &Method::POST) => "nutrition.postPhotoUpload",
        ("photo-uploads/{id}", &Method::DELETE) => "nutrition.removePhotoUpload",
        ("photo-uploads/{id}/attach", &Method::POST) => "nutrition.attachPhotoUpload",
        ("photos/{id}", &Method::DELETE) => "nutrition.removePhoto",
        ("plan", &Method::PATCH) => "nutrition.patchPlan",
        ("check-ins/{id}/decision", &Method::POST) => "nutrition.postCheckInDecision",
        ("recipes", &Method::POST) => "nutrition.postRecipe",
        ("recipes/import", &Method::POST) => "nutrition.importRecipe",
        ("recipes/match-ingredient", &Method::POST) => "nutrition.matchIngredient",
        ("recipes/{id}", &Method::PATCH) => "nutrition.patchRecipe",
        ("recipes/{id}", &Method::PUT) => "nutrition.putRecipe",
        ("recipes/{id}", &Method::DELETE) => "nutrition.removeRecipe",
        ("recipes/{id}/copy", &Method::POST) => "nutrition.postRecipeCopy",
        ("recipes/{id}/log", &Method::POST) => "nutrition.postRecipeLog",
        ("recipes/{id}/photo-uploads", &Method::POST) => "nutrition.postRecipePhotoUpload",
        ("recipes/{id}/photo", &Method::PUT) => "nutrition.putRecipePhoto",
        ("recipes/{id}/photo", &Method::DELETE) => "nutrition.deleteRecipePhoto",
        _ => return None,
    })
}

fn number(v: &Value, min: f64, max: f64) -> Option<f64> {
    v.as_f64().filter(|n| (min..=max).contains(n))
}
/// How much of a recipe is logged.
fn portion(unit: &Value, amount: &Value) -> Option<f64> {
    match unit.as_str()? {
        "servings" => Some((number(amount, 0.01, 50.)? * 100.).round() / 100.),
        "grams" => Some(number(amount, 1., 10_000.)?.round()),
        _ => None,
    }
}
fn text(v: &Value, max: usize) -> Option<&str> {
    Some(js_trim(v.as_str()?)).filter(|s| s.encode_utf16().count() <= max)
}
fn optional(v: &Value, max: usize) -> Option<Option<&str>> {
    if v.is_null() {
        return Some(None);
    }
    let s = text(v, max)?;
    Some((!s.is_empty()).then_some(s))
}
fn clock(v: &Value) -> Option<(u8, u8)> {
    let bytes = v.as_str()?.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes[..2].iter().chain(&bytes[3..]).all(u8::is_ascii_digit)
    {
        return None;
    }
    let hour = (bytes[0] - b'0') * 10 + bytes[1] - b'0';
    let minute = (bytes[3] - b'0') * 10 + bytes[4] - b'0';
    (hour < 24 && minute < 60).then_some((hour, minute))
}

fn fresh(v: &Value) -> Option<Uuid> {
    parse_uuid(v.as_str()?).filter(|id| id.get_version_num() == 4)
}
fn timed(data: &mut Value, fields: &Fields, required: bool) -> Option<()> {
    if required || fields.contains_key("date") {
        data["localDate"] = json!(diary::date(fields.get("date")?.as_str()?)?)
    }
    if required || fields.contains_key("time") {
        let (h, m) = clock(fields.get("time")?)?;
        data["loggedHour"] = json!(h);
        data["loggedMinute"] = json!(m);
    }
    Some(())
}

const MACROS: [(&str, &str); 5] = [
    ("caloriesKcal", "caloriesKcal"),
    ("proteinGrams", "proteinG"),
    ("carbsGrams", "carbsG"),
    ("fatGrams", "fatG"),
    ("fiberGrams", "fiberG"),
];

fn entry(fields: &Fields, create: bool) -> Option<Value> {
    let mut data = json!({});
    if create {
        if fields.get("kind")? != "quick_add"
            || fields.get("volumeMl").is_some_and(|v| !v.is_null())
        {
            return None;
        }
        data["kind"] = json!("quick_add");
        data["id"] = json!(fresh(fields.get("id")?)?);
    } else {
        if fields.contains_key("servingLabel") {
            return None;
        }
        if let Some(v) = fields.get("quantity") {
            if fields.contains_key("name") || fields.contains_key("nutrients") {
                return None;
            }
            data["servingQuantity100"] = json!((number(v, 0.01, 100.)? * 100.).round() as i32)
        }
        if let Some(v) = fields.get("volumeMl") {
            data["volumeMl10"] = if v.is_null() {
                Value::Null
            } else {
                json!((number(v, 0.1, 5000.)? * 10.).round() as i32)
            }
        }
    }
    timed(&mut data, fields, create)?;
    if create || fields.contains_key("name") {
        data["name"] = json!(
            optional(fields.get("name").unwrap_or(&Value::Null), 120)?.unwrap_or("Quick add")
        );
    }
    if create || fields.contains_key("nutrients") {
        let n = fields.get("nutrients")?.as_object()?;
        if !create && !MACROS.iter().any(|(k, _)| n.contains_key(*k)) {
            return None;
        }
        for (k, out) in MACROS {
            if !create && !n.contains_key(k) {
                continue;
            }
            let amount = if k == "caloriesKcal" {
                number(n.get(k)?, 0., 10000.)?
            } else {
                match n.get(k) {
                    None | Some(Value::Null) => 0.,
                    Some(v) => number(v, 0., 1000.)?,
                }
            };
            data[format!("{out}100")] = json!((amount * 100.).round() as i32);
        }
    }
    (!data.as_object()?.is_empty()).then_some(data)
}

fn copies(fields: &Fields) -> Option<Value> {
    let entries = fields.get("entries")?.as_array()?;
    if !(1..=100).contains(&entries.len()) {
        return None;
    }
    let mut rows = Vec::with_capacity(entries.len());
    for row in entries {
        rows.push(json!({"id":fresh(&row["id"])?,"entryId":parse_uuid(row["entryId"].as_str()?)?}))
    }
    let mut data = json!({"copies":rows,"localDate":diary::date(fields.get("date")?.as_str()?)?});
    timed(&mut data, fields, false)?;
    Some(data)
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

fn command(action: &str, fields: &Fields) -> Option<Value> {
    match action {
        "nutrition.postWater" => {
            let mut data = json!({"id":fresh(fields.get("id")?)?,"volumeTenthsMl":(number(fields.get("volumeMl")?,0.1,5000.)?*10.).round() as i32});
            timed(&mut data, fields, true)?;
            Some(data)
        }
        "nutrition.putFluidGoal" => {
            Some(json!({"goalMl":number(fields.get("goalMl")?,500.,8000.)?.round() as i32}))
        }
        "nutrition.postEntry" => entry(fields, true),
        "nutrition.patchEntry" => entry(fields, false),
        "nutrition.postEntryCopies" => copies(fields),
        "nutrition.patchDay" => {
            let mut data = json!({});
            if let Some(v) = fields.get("notes") {
                data["notes"] = json!(optional(v, 2000)?)
            }
            if let Some(v) = fields.get("status") {
                if !matches!(v.as_str()?, "normal" | "incomplete" | "fasting") {
                    return None;
                }
                data["status"] = v.clone()
            }
            (!data.as_object()?.is_empty()).then_some(data)
        }
        "nutrition.postCustomFood" => custom(fields, true),
        "nutrition.putCustomFood" => custom(fields, false),
        "nutrition.patchRecipe" => Some(
            json!({"visibility":match fields.get("visibility")?.as_str()?{
                "friends"=>"followers","private"=>"private",_=>return None
            }}),
        ),
        "nutrition.postRecipeLog" => {
            let amount = portion(fields.get("unit")?, fields.get("amount")?)?;
            let mut data = json!({"unit":fields["unit"],"amount":amount});
            timed(&mut data, fields, true)?;
            Some(data)
        }
        "nutrition.postRecipeCopy"
        | "nutrition.removeWater"
        | "nutrition.undoRemoveWater"
        | "nutrition.deleteEntry"
        | "nutrition.restoreEntry"
        | "nutrition.removeRecipe"
        | "nutrition.removeCustomFood" => Some(json!({})),
        _ => None,
    }
}

fn envelope<const KEY: bool, const BODY: bool>(
    action: &str,
    params: &Params,
    input: &AppInput<KEY, BODY>,
) -> Option<Value> {
    if let Some(id) = params.get("id") {
        parse_uuid(id)?;
    }
    if let Some(date) = params.get("date") {
        diary::date(date)?;
    }
    let (key, hash) = input.receipt.as_ref()?;
    let data = command(action, &input.fields)?;
    let mut envelope = json!({"data":data,"key":key,"hash":hash});
    if matches!(
        action,
        "nutrition.postRecipeLog" | "nutrition.postRecipeCopy"
    ) {
        envelope["id"] = json!(fresh(input.fields.get("id")?)?);
    }
    Some(envelope)
}

/// Every change here has an `Idempotency-Key`, and the two routes without one
/// save nothing. So a busy database always means: send it again.
pub(super) async fn write<const KEY: bool, const BODY: bool>(
    reader: State<PgPool>,
    writer: Extension<Writer>,
    user: Extension<User>,
    path: MatchedPath,
    params: Path<Params>,
    uri: Uri,
    input: AppInput<KEY, BODY>,
) -> Response {
    let reply = change(reader, writer, user, path, params, uri, input).await;
    Contract::App.repeat(reply.unwrap_or_else(|r| r), Repeat::Safe)
}

async fn change<const KEY: bool, const BODY: bool>(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    path: MatchedPath,
    Path(params): Path<Params>,
    uri: Uri,
    input: AppInput<KEY, BODY>,
) -> Reply {
    let pool = writer.0.as_ref().ok_or_else(paused)?;
    let action = action(path.as_str(), &input.method).ok_or_else(failed)?;
    let native = std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1");
    if native && matches!(action, "nutrition.postEntry" | "nutrition.patchEntry") {
        return entries::save(
            &reader,
            &writer,
            &user.id,
            params.get("id").map(String::as_str),
            &input,
        )
        .await;
    }
    if native
        && matches!(
            action,
            "nutrition.attachPhotoUpload"
                | "nutrition.putRecipePhoto"
                | "nutrition.putFoodPicture"
                | "nutrition.deleteFoodPicture"
        )
    {
        return photos::app::apply(
            reader,
            writer,
            user,
            action,
            params.get("id").ok_or_else(failed)?,
            input,
        )
        .await;
    }
    if native && !KEY {
        use crate::public::nutrition_routes::recipes as shared;
        return match action {
            "nutrition.importRecipe" => {
                shared::import::load::<true>(reader, user, input.fields).await
            }
            "nutrition.matchIngredient" => {
                shared::suggestion::find::<true>(reader, user, input.fields).await
            }
            _ => Err(failed()),
        }
        .map_err(|r| {
            if r.status() == StatusCode::BAD_REQUEST {
                invalid(true, "", "Invalid recipe request.")
            } else {
                r
            }
        });
    }
    if native
        && matches!(
            action,
            "nutrition.patchPlan" | "nutrition.postCheckInDecision"
        )
    {
        return crate::public::nutrition_routes::plan::app::change(
            &reader,
            pool,
            &user.id,
            params.get("id").map(String::as_str),
            &input,
        )
        .await;
    }
    let kind = match action {
        "nutrition.postRecipePhotoUpload" => "recipe",
        "nutrition.postPhotoUpload" => "meal",
        _ => "food",
    };
    let command = if native && matches!(action, "nutrition.postRecipe" | "nutrition.putRecipe") {
        Some(recipes::save(&reader, pool, &user.id, &params, &input).await?)
    } else if native
        && matches!(
            action,
            "nutrition.postPhotoUpload"
                | "nutrition.postFoodPictureUpload"
                | "nutrition.postRecipePhotoUpload"
                | "nutrition.deleteRecipePhoto"
                | "nutrition.removePhotoUpload"
                | "nutrition.removePhoto"
        )
    {
        if params.get("id").is_some_and(|v| parse_uuid(v).is_none()) {
            return Err(crate::not_found("Photo not found."));
        }
        let (key, hash) = input.receipt.as_ref().ok_or_else(failed)?;
        let data = match action {
            "nutrition.removePhotoUpload" => json!({}),
            "nutrition.deleteRecipePhoto" => {
                json!({"action":"delete","now":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true)})
            }
            "nutrition.removePhoto" => {
                let entry = url::form_urlencoded::parse(input.query.as_bytes())
                    .find(|(k, _)| k == "entryId")
                    .map(|(_, v)| {
                        parse_uuid(&v).ok_or_else(|| {
                            invalid(true, "entryId", "entryId must be the id of an entry")
                        })
                    })
                    .transpose()?;
                json!({"now":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"entryId":entry})
            }
            _ => photos::app_reservation(&user.id, &input.fields, kind)?,
        };
        Some(json!({"data":data,"key":key,"hash":hash}))
    } else {
        envelope(action, &params, &input)
    };
    if !uri.path().contains('%')
        && let Some(data) = command
    {
        let reply = dispatch(
            pool,
            &user.id,
            action,
            input.method.clone(),
            uri,
            &params,
            data,
        )
        .await;
        let handoff = reply.status() == StatusCode::NO_CONTENT
            && reply
                .headers()
                .get("x-kamille-write")
                .is_some_and(|v| v == "unexecuted");
        let reply = if handoff
            && native
            && matches!(
                action,
                "nutrition.postRecipeCopy" | "nutrition.removeRecipe"
            ) {
            let source = params
                .get("id")
                .and_then(|id| parse_uuid(id))
                .ok_or_else(failed)?;
            let new_id = if action == "nutrition.postRecipeCopy" {
                Some(fresh(input.fields.get("id").ok_or_else(failed)?).ok_or_else(failed)?)
            } else {
                None
            };
            recipes::files(
                &reader,
                pool,
                &user,
                source,
                new_id,
                input.receipt.as_ref().ok_or_else(failed)?,
            )
            .await?
        } else if handoff && native {
            return Err(match action {
                // The amount fits, so grams need a weight that the recipe does not have.
                "nutrition.postRecipeLog" => invalid(
                    true,
                    if input.fields.get("unit").is_some_and(|unit| unit == "grams") {
                        "unit"
                    } else {
                        "amount"
                    },
                    AMOUNT,
                ),
                "nutrition.putRecipe"
                    if recipes::in_itself(&reader, &user.id, &params, &input.fields).await? =>
                {
                    invalid(true, "ingredients", ITSELF)
                }
                _ => photos::app::declined(&reader, &user.id, &input.fields, action).await,
            });
        } else if handoff {
            return Err(paused());
        } else {
            reply
        };
        let result = outcome(action, reply).await?;
        let status = StatusCode::from_u16(
            result["status"]
                .as_u64()
                .and_then(|n| n.try_into().ok())
                .ok_or_else(failed)?,
        )
        .map_err(|_| failed())?;
        if !matches!(
            status,
            StatusCode::OK | StatusCode::CREATED | StatusCode::NO_CONTENT
        ) {
            return Err(failed());
        }
        let replayed = result["replayed"].as_bool().ok_or_else(failed)?;
        let mut response = if status == StatusCode::NO_CONTENT {
            status.into_response()
        } else {
            let result = &result["result"];
            let id = || {
                result["id"]
                    .as_str()
                    .and_then(parse_uuid)
                    .ok_or_else(failed)
            };
            match action {
                "nutrition.postPhotoUpload"
                | "nutrition.postFoodPictureUpload"
                | "nutrition.postRecipePhotoUpload" => {
                    photos::app_ticket(&reader, pool, &user.id, id()?, kind).await?
                }
                "nutrition.patchDay" => {
                    diary::read(
                        State(reader),
                        Extension(writer),
                        Extension(user),
                        Path(params["date"].clone()),
                    )
                    .await?
                }
                "nutrition.putFluidGoal" => diary::goal(&reader, &user.id).await?,
                "nutrition.postWater" | "nutrition.undoRemoveWater" => {
                    diary::water(&reader, &user.id, id()?).await?
                }
                "nutrition.postCustomFood" | "nutrition.putCustomFood" => {
                    crate::food_details::detail(
                        State(reader),
                        Extension(user),
                        Path(id()?.to_string()),
                    )
                    .await
                    .into_response()
                }
                "nutrition.postEntryCopies" => {
                    let ids: Option<Vec<_>> = result["ids"]
                        .as_array()
                        .ok_or_else(failed)?
                        .iter()
                        .map(|v| parse_uuid(v.as_str()?))
                        .collect();
                    diary::by_ids(&reader, &writer, &user.id, &ids.ok_or_else(failed)?, true)
                        .await?
                }
                "nutrition.postEntry"
                | "nutrition.patchEntry"
                | "nutrition.restoreEntry"
                | "nutrition.postRecipeLog" => {
                    diary::by_ids(&reader, &writer, &user.id, &[id()?], false).await?
                }
                "nutrition.postRecipe"
                | "nutrition.putRecipe"
                | "nutrition.patchRecipe"
                | "nutrition.postRecipeCopy" => {
                    let recipe_id = id()?.to_string();
                    let found = if std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
                        crate::recipe_reads::direct::app_recipe(
                            &reader, &writer, &user.id, &recipe_id,
                        )
                        .await
                        .into_response()
                    } else {
                        crate::recipe_reads::recipe(
                            State(reader),
                            Extension(user.clone()),
                            Path(recipe_id.clone()),
                        )
                        .await
                        .into_response()
                    };
                    if !native && found.status() == StatusCode::NO_CONTENT {
                        // The change is saved, but cannot be shown without the workers.
                        paused()
                    } else {
                        found
                    }
                }
                _ => return Err(failed()),
            }
        };
        if response.status().is_success() {
            *response.status_mut() = status;
            if replayed {
                response
                    .headers_mut()
                    .insert("idempotency-replayed", HeaderValue::from_static("true"));
            }
        }
        return Ok(response);
    }
    if native {
        if params.get("id").is_some_and(|id| parse_uuid(id).is_none()) {
            return Err(crate::not_found("Item not found."));
        }
        if action == "nutrition.postRecipeLog"
            && let (Some(unit @ Value::String(_)), Some(sent @ Value::Number(_))) =
                (input.fields.get("unit"), input.fields.get("amount"))
            && matches!(unit.as_str(), Some("servings" | "grams"))
            && portion(unit, sent).is_none()
        {
            return Err(invalid(true, "amount", AMOUNT));
        }
        return Err(invalid(true, "", "Invalid nutrition request."));
    }
    Err(paused())
}

async fn dispatch(
    pool: &PgPool,
    user: &str,
    action: &str,
    method: Method,
    uri: Uri,
    params: &Params,
    envelope: Value,
) -> Response {
    let body = Bytes::from(envelope.to_string());
    let write = Extension(VerifiedWrite {
        user_id: user.to_owned(),
        operation_id: Uuid::new_v4(),
    });
    let db = State(pool.clone());
    match action {
        "nutrition.postPhotoUpload"
        | "nutrition.postFoodPictureUpload"
        | "nutrition.removePhotoUpload"
        | "nutrition.removePhoto" => {
            crate::mobile_nutrition_writes::write(db, write, method, uri, body).await
        }
        "nutrition.patchDay" => crate::day_mutations::write(db, write, uri, body)
            .await
            .into_response(),
        "nutrition.postWater" => crate::mutations::log_water(db, write, uri, body)
            .await
            .into_response(),
        "nutrition.removeWater" | "nutrition.undoRemoveWater" => {
            crate::mutations::water(db, write, Path(params["id"].clone()), method, uri, body)
                .await
                .into_response()
        }
        "nutrition.putFluidGoal" => crate::fluid_mutations::write::<true>(db, write, body)
            .await
            .into_response(),
        "nutrition.postCustomFood" | "nutrition.putCustomFood" | "nutrition.removeCustomFood" => {
            crate::custom_food_write::write(db, write, method, uri, body)
                .await
                .into_response()
        }
        "nutrition.postEntry" => crate::log_mutations::write(db, write, body)
            .await
            .into_response(),
        "nutrition.postEntryCopies" => crate::copy_mutations::write::<true>(db, write, body).await,
        "nutrition.patchEntry" => crate::portion_mutations::write(db, write, uri, body).await,
        "nutrition.deleteEntry" | "nutrition.restoreEntry" => {
            crate::entry_mutations::write(db, write, method, uri, body)
                .await
                .into_response()
        }
        "nutrition.postRecipePhotoUpload" | "nutrition.deleteRecipePhoto" => {
            crate::recipe_photos::write_app(db, write, method, uri, body).await
        }
        "nutrition.removeRecipe" => {
            crate::recipe_delete_mutations::write(db, write, uri, body).await
        }
        "nutrition.postRecipeLog"
        | "nutrition.postRecipe"
        | "nutrition.putRecipe"
        | "nutrition.patchRecipe"
        | "nutrition.postRecipeCopy" => {
            crate::recipe_editor::write_app(db, write, method, uri, body).await
        }
        _ => failed(),
    }
}

async fn outcome(action: &str, reply: Response) -> Result<Value, Response> {
    let status = reply.status();
    let bytes = to_bytes(reply.into_body(), 65536)
        .await
        .map_err(|_| failed())?;
    let payload: Value = serde_json::from_slice(&bytes).map_err(|_| failed())?;
    if status == StatusCode::OK {
        return Ok(payload);
    }
    let conflict = |code: &str, message: &str| {
        (
            StatusCode::CONFLICT,
            Json(json!({"error":{"code":code,"message":message}})),
        )
            .into_response()
    };
    Err(match payload["code"].as_str() {
        Some("idempotency_key_reused") => conflict(
            "idempotency_key_reused",
            "This Idempotency-Key belongs to another request.",
        ),
        Some("version_conflict") => conflict(
            "version_conflict",
            "This recipe has changed. Reload it and try again.",
        ),
        Some("id_taken") => conflict("id_taken", "That id is already in use."),
        Some("not_found") => match action {
            "nutrition.removeWater" | "nutrition.undoRemoveWater" => crate::not_found(WATER),
            "nutrition.removeCustomFood" | "nutrition.putCustomFood" => crate::not_found(FOOD),
            "nutrition.putRecipe"
            | "nutrition.postRecipePhotoUpload"
            | "nutrition.deleteRecipePhoto"
            | "nutrition.removeRecipe"
            | "nutrition.postRecipeCopy"
            | "nutrition.patchRecipe" => crate::not_found(RECIPE),
            "nutrition.postRecipeLog" => (
                StatusCode::NOT_FOUND,
                Json(json!({"error":{"code":"not_found","message":RECIPE,"missing":"recipe"}})),
            )
                .into_response(),
            _ => crate::not_found(ENTRY),
        },
        Some(crate::database::BUSY) => Contract::App.busy(Repeat::Safe),
        Some("bad_request" | "invalid") => invalid(true, "", "Invalid nutrition request"),
        _ => failed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_and_rounding_follow_the_app_contract() {
        for raw in [
            "8:30", "24:00", "12:60", "-1:00", "00:0 ", "02:03:00", "１２:3",
        ] {
            assert_eq!(clock(&json!(raw)), None)
        }
        let mut f = json!({"id":"69FA7829-E6B5-4AD3-A96D-5B8EBE4DD32A","time":"23:59","date":"2024-02-29","volumeMl":312.35,"userId":"other","key":"ignored"});
        assert_eq!(
            command("nutrition.postWater", f.as_object().unwrap()),
            Some(
                json!({"id":"69fa7829-e6b5-4ad3-a96d-5b8ebe4dd32a","loggedHour":23,"loggedMinute":59,"localDate":"2024-02-29","volumeTenthsMl":3124})
            )
        );
        f["id"] = json!("69FA7829-E6B5-5AD3-A96D-5B8EBE4DD32A");
        assert!(command("nutrition.postWater", f.as_object().unwrap()).is_none());
    }
    #[test]
    fn partial_update_preserves_omission() {
        let patch = |v: Value| command("nutrition.patchEntry", v.as_object().unwrap());
        assert_eq!(
            patch(json!({"time":"07:30"})),
            Some(json!({"loggedHour":7,"loggedMinute":30}))
        );
        assert_eq!(
            patch(json!({"volumeMl":null})),
            Some(json!({"volumeMl10":null}))
        );
        assert_eq!(
            patch(json!({"nutrients":{"proteinGrams":null}})),
            Some(json!({"proteinG100":0}))
        );
        assert!(patch(json!({"name":"renamed","quantity":1})).is_none());
        assert!(patch(json!({"servingLabel":"250 g","quantity":1})).is_none());
    }
    #[test]
    fn custom_food_retains_volume_for_older_clients() {
        let mut sent = json!({"name":" Tea ","brand":null,"barcode":null,"nutrientsBasis":"per_serving",
            "serving":{"label":"Cup","grams":200},"nutrients":{"caloriesKcal":12.5,"carbsGrams":1.5,"fatGrams":0,"proteinGrams":0,"fiberGrams":0}});
        let data = command("nutrition.putCustomFood", sent.as_object().unwrap()).unwrap();
        assert_eq!(data["caloriesKcal"], 625);
        assert_eq!(data["keepVolume"], true);
        sent["serving"]["volumeMl"] = Value::Null;
        assert_eq!(
            command("nutrition.putCustomFood", sent.as_object().unwrap()).unwrap()["keepVolume"],
            false
        );
    }
    #[tokio::test]
    async fn error_does_not_publish_private_proof() {
        let e = outcome(
            "nutrition.postEntry",
            (
                StatusCode::CONFLICT,
                Json(json!({"code":"idempotency_key_reused","key":"private"})),
            )
                .into_response(),
        )
        .await
        .unwrap_err();
        assert_eq!(e.status(), StatusCode::CONFLICT);
        let data: Value =
            serde_json::from_slice(&to_bytes(e.into_body(), 512).await.unwrap()).unwrap();
        assert_eq!(data["error"]["code"], "idempotency_key_reused");
        assert!(data["error"].get("key").is_none());
    }
}
