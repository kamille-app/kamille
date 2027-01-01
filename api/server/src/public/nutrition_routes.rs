//! Browser-facing nutrition routes. Derive identity and operation IDs here.
//! Only normalized fields from the web schemas reach the restricted writers.
pub(super) mod day;
pub(super) mod entries;
pub(super) mod photos;
pub(super) mod plan;
pub(super) mod providers;
pub(super) mod recipes;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
use super::{
    Contract, Repeat, Writer, contract,
    input::{Input, invalid},
};
use crate::{ApiError, User, js_trim, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
};
pub(crate) use providers::food_picture_work;
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(recipes::routes())
        .merge(photos::routes())
        .merge(providers::routes())
        .merge(entries::routes())
        .merge(crate::water::routes())
        .route("/api/nutrition/day", get(day::get).patch(day::update))
        .merge(crate::entry_reads::routes())
        .merge(crate::nutrition::routes())
        .route("/api/nutrition/week", get(crate::nutrition_stats::week))
        .route(
            "/api/nutrition/profile",
            get(crate::nutrition_profile::profile).put(plan::save),
        )
        .route("/api/nutrition/strategy", get(plan::strategy))
        .route("/api/nutrition/goals", put(plan::save))
        .route("/api/nutrition/program", put(plan::save))
        .route("/api/nutrition/check-ins", post(plan::decide))
        .route("/api/nutrition/water", post(log_water))
        .route("/api/nutrition/water/{id}", delete(delete_water))
        .route("/api/nutrition/fluid-goal", put(fluid_goal))
        .route("/api/recipes/sharing", put(sharing))
        .route("/api/nutrition/entries/{id}", delete(change_entry))
        .route("/api/nutrition/entries/{id}/restore", post(change_entry))
        .route("/api/nutrition/entries/remove", post(remove_entries))
        .route("/api/nutrition/foods/custom", post(custom_food))
        .route(
            "/api/nutrition/foods/custom/{id}",
            patch(custom_food).delete(delete_food),
        )
}

type Fields = Map<String, Value>;
type Failure = (StatusCode, Json<Value>);
type Web = Result<Response, Response>;

fn operation(user: &User) -> Extension<VerifiedWrite> {
    Extension(VerifiedWrite {
        user_id: user.id.clone(),
        operation_id: Uuid::new_v4(),
    })
}

fn writer(Writer(pool): Writer) -> Result<State<PgPool>, Response> {
    pool.map(State)
        .ok_or_else(|| Contract::Web.error(StatusCode::SERVICE_UNAVAILABLE))
}

fn command(data: Value) -> Bytes {
    json!({"data":data}).to_string().into()
}

fn bad() -> Response {
    invalid(false, "", "Invalid nutrition details")
}
fn missing(what: &'static str) -> Response {
    ApiError::not_found(what).into_response()
}
fn failed() -> Response {
    Contract::Web.error(StatusCode::INTERNAL_SERVER_ERROR)
}
/// For a step before anything is saved, and for a change that only sets the same
/// values or IDs again.
fn safe(e: ApiError) -> Response {
    e.repeat(Repeat::Safe).into_response()
}
/// For the read that answers a saved change, when a repeat would save it twice
/// or be refused.
fn check_first(e: ApiError) -> Response {
    e.repeat(Repeat::CheckFirst).into_response()
}
fn busy() -> Response {
    Contract::Web.busy(Repeat::Safe)
}
// The writers behind these answers save everything or nothing.
fn error((status, _): Failure, name: &'static str) -> Response {
    match status {
        StatusCode::SERVICE_UNAVAILABLE => busy(),
        StatusCode::NOT_FOUND => missing(name),
        StatusCode::BAD_REQUEST => bad(),
        _ => failed(),
    }
}

fn number(fields: &Fields, name: &str, min: f64, max: f64) -> Option<f64> {
    fields
        .get(name)?
        .as_f64()
        .filter(|n| (min..=max).contains(n))
}
fn integer(fields: &Fields, name: &str, max: i32) -> Option<i32> {
    let n = number(fields, name, 0., max as f64)?;
    (n.fract() == 0.).then_some(n as i32)
}
fn optional_text<'a>(fields: &'a Fields, name: &str, max: usize) -> Option<&'a str> {
    let text = match fields.get(name) {
        None => "",
        Some(v) => js_trim(v.as_str()?),
    };
    (text.encode_utf16().count() <= max).then_some(text)
}

fn water(fields: &Fields) -> Option<Value> {
    let mut data = json!({
        "localDate":fields.get("localDate")?.as_str()?,
        "loggedHour":integer(fields,"loggedHour",23)?,
        "loggedMinute":if fields.contains_key("loggedMinute") {integer(fields,"loggedMinute",59)?}else{0},
        "volumeTenthsMl":(number(fields,"volumeMl",0.,5000.)?*10.).round() as i32,
    });
    if fields.contains_key("clientRequestId") {
        data["clientRequestId"] = json!(optional_text(fields, "clientRequestId", 200)?);
    }
    Some(data)
}

async fn log_water(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let data = water(&fields).ok_or_else(bad)?;
    let Json(reply) =
        crate::mutations::log_water(writer(pool)?, operation(&user), uri, command(data))
            .await
            .map_err(|e| {
                if e.1.0["code"] == "request_conflict" {
                    ApiError::Web(StatusCode::CONFLICT, contract::REUSED_ID).into_response()
                } else {
                    error(e, "That water log was removed.")
                }
            })?;
    let status = match reply["replayed"].as_bool() {
        Some(true) => StatusCode::OK,
        Some(false) => StatusCode::CREATED,
        None => return Err(failed()),
    };
    Ok((status, Json(reply)).into_response())
}

async fn delete_water(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Path(id): Path<String>,
) -> Web {
    const MISSING: &str = "Water log not found";
    let id = parse_uuid(&id).ok_or_else(|| missing(MISSING))?;
    let Json(value) = crate::mutations::water(
        writer(pool)?,
        operation(&user),
        Path(id.to_string()),
        Method::DELETE,
        uri,
        command(json!({})),
    )
    .await
    .map_err(|e| error(e, MISSING))?;
    if value["id"] != id.to_string() {
        return Err(failed());
    }
    Ok(Json(json!({"water":value})).into_response())
}

async fn fluid_goal(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let goal = number(&fields, "goalMl", 500., 8000.)
        .ok_or_else(bad)?
        .round() as i32;
    let reply = crate::fluid_mutations::write::<false>(
        writer(pool)?,
        operation(&user),
        command(json!({"goalMl":goal})),
    )
    .await
    .map_err(|e| error(e, "Fluid goal not found"))?;
    Ok(reply.into_response())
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
    let sharing = crate::nutrition::sharing_of(&reader, &user.id)
        .await
        .map_err(|e| safe(ApiError::database(e, "Failed to load recipe sharing")))?;
    Ok(Json(json!({"sharing":sharing})).into_response())
}

async fn change_entry(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    method: Method,
    uri: Uri,
    Path(id): Path<String>,
) -> Web {
    const MISSING: &str = "Entry not found";
    parse_uuid(&id).ok_or_else(|| missing(MISSING))?;
    let restore = method == Method::POST;
    let Json(value) = crate::entry_mutations::write(
        writer(pool)?,
        operation(&user),
        method,
        uri,
        command(json!({})),
    )
    .await
    .map_err(|e| error(e, MISSING))?;
    Ok(Json(if restore {
        json!({"entry":value})
    } else {
        value
    })
    .into_response())
}

async fn remove_entries(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let reply = crate::remove_mutations::write(
        writer(pool)?,
        operation(&user),
        command(json!({"ids":fields.get("ids")})),
    )
    .await
    .map_err(|e| error(e, "Entry not found"))?;
    Ok(reply.into_response())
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

// toFixed rounds the exact binary value, unlike Math.round(n * scale).
// Detect exact ties (not rounded products) before Rust's ties-to-even.
pub(super) fn fixed(n: f64, digits: u32) -> i64 {
    let scale = 10_f64.powi(digits as i32);
    let scaled = n * scale;
    if (n * 2_f64.powi(digits as i32)).fract() == 0.5 {
        scaled.round() as i64
    } else {
        (format!("{n:.precision$}", precision = digits as usize)
            .parse::<f64>()
            .unwrap()
            * scale)
            .round() as i64
    }
}

fn taken() -> Response {
    ApiError::Web(StatusCode::CONFLICT, "That id is already in use.").into_response()
}
fn unavailable() -> Response {
    Contract::Web.error(StatusCode::SERVICE_UNAVAILABLE)
}
async fn result(response: Response, missing_text: &'static str) -> Result<Value, Response> {
    match response.status() {
        StatusCode::OK => {
            let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
                .await
                .map_err(|_| failed())?;
            serde_json::from_slice(&bytes).map_err(|_| failed())
        }
        StatusCode::NOT_FOUND => Err(missing(missing_text)),
        StatusCode::BAD_REQUEST => Err(bad()),
        StatusCode::NO_CONTENT => Err(unavailable()),
        StatusCode::SERVICE_UNAVAILABLE => Err(busy()),
        _ => Err(failed()),
    }
}
