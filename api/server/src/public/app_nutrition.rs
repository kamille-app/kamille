//! Token client endpoints. Request digests cover the original bytes. Command
//! envelopes, generated identifiers and provider jobs are built here.
pub(super) mod diary;
mod writes;
use super::{
    Contract, Writer,
    effects::{self, AppInput},
    input::invalid,
    nutrition_routes::providers,
};
use crate::{User, nutrition::js_trim, pagination::param, parse_uuid};
use axum::{
    Extension, Json, Router,
    extract::{MatchedPath, Path, Query, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;
use writes::write;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(crate::mobile_custom_foods::routes())
        .route(
            "/api/v1/nutrition/check-ins",
            get(crate::recipe_reads::check_ins),
        )
        .route(
            "/api/v1/nutrition/check-ins/{id}/decision",
            post(write::<true, true>),
        )
        .route("/api/v1/nutrition/custom-foods", post(write::<true, true>))
        .route(
            "/api/v1/nutrition/custom-foods/{id}",
            put(write::<true, true>).delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/days/{date}",
            get(diary::read).patch(write::<true, true>),
        )
        .route("/api/v1/nutrition/entries", post(write::<true, true>))
        .route("/api/v1/nutrition/entries/copy", post(write::<true, true>))
        .route(
            "/api/v1/nutrition/entries/{id}",
            delete(write::<true, false>).patch(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/entries/{id}/picture-candidates",
            get(read),
        )
        .route(
            "/api/v1/nutrition/entries/{id}/picture-uploads",
            post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/entries/{id}/picture",
            put(write::<true, true>).delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/entries/{id}/restore",
            post(write::<true, false>),
        )
        .route("/api/v1/nutrition/expenditure", get(read))
        .route("/api/v1/nutrition/fluid-goal", put(write::<true, true>))
        .route("/api/v1/nutrition/foods", get(search))
        .route("/api/v1/nutrition/foods/{id}", get(read))
        .route("/api/v1/nutrition/foods/barcode/{code}", get(read))
        .route(
            "/api/v1/nutrition/photo-uploads",
            get(read).post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/photo-uploads/{id}",
            delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/photo-uploads/{id}/attach",
            post(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/photos/{id}",
            delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/plan",
            get(read).patch(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/recipes",
            get(read).post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/import",
            post(write::<false, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/match-ingredient",
            post(write::<false, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}",
            get(read)
                .put(write::<true, true>)
                .patch(write::<true, true>)
                .delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}/copy",
            post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}/log",
            post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}/photo",
            put(write::<true, true>).delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}/photo-uploads",
            post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/statistics",
            get(crate::nutrition_stats::statistics),
        )
        .route("/api/v1/nutrition/water", post(write::<true, true>))
        .route("/api/v1/nutrition/water/{id}", delete(write::<true, false>))
        .route(
            "/api/v1/nutrition/water/{id}/restore",
            post(write::<true, false>),
        )
}

type Params = HashMap<String, String>;
type Reply = Result<Response, Response>;

fn failed() -> Response {
    Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR)
}
fn paused() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

pub(crate) use super::files::avatar as recipe_avatar;
pub(crate) async fn recipe_photo(
    writer: &Writer,
    viewer: &str,
    owner: &str,
    file: Uuid,
) -> (Option<String>, Option<String>) {
    let url = |variant| async move {
        let response = super::files::redirect(writer, owner, file, variant, owner != viewer)
            .await
            .ok()?;
        Some(
            response
                .headers()
                .get("location")?
                .to_str()
                .ok()?
                .to_owned(),
        )
    };
    tokio::join!(url(None), url(Some("medium")))
}
fn lookup_error(mut err: Response, scan: bool) -> Response {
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
        return crate::mobile::not_found("Food not found.");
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
        return crate::mobile::not_found("Food not found.");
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

async fn read(
    reader: State<PgPool>,
    Extension(writer): Extension<Writer>,
    user: Extension<User>,
    path: MatchedPath,
    Path(params): Path<Params>,
    query: Query<Vec<(String, String)>>,
    input: AppInput<false, false>,
) -> Response {
    if std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
        match path.as_str() {
            "/api/v1/nutrition/photo-uploads" => {
                return super::nutrition_routes::photos::open(&reader.0, &writer, &user.id)
                    .await
                    .unwrap_or_else(|r| r);
            }
            "/api/v1/nutrition/entries/{id}/picture-candidates" => {
                return candidates(
                    reader,
                    writer,
                    user,
                    params.get("id").map(String::as_str),
                    query.0,
                )
                .await
                .unwrap_or_else(|r| r);
            }
            "/api/v1/nutrition/plan" => {
                let Some(db) = writer.0 else { return paused() };
                let today = match crate::due_tasks::day_for(
                    &reader.0,
                    &user.id,
                    param(&query.0, "timeZone"),
                )
                .await
                {
                    Ok((today, _)) => today,
                    Err(r) => return r,
                };
                return checked(
                    crate::expenditure::plan_reads::read(
                        &reader.0,
                        &user.id,
                        today,
                        None,
                        Some(&db),
                    )
                    .await
                    .into_response(),
                );
            }
            "/api/v1/nutrition/expenditure" => {
                return checked(
                    crate::expenditure::expenditure::<true>(reader, user, query)
                        .await
                        .into_response(),
                );
            }

            "/api/v1/nutrition/recipes" => {
                return crate::recipe_reads::direct::app_list(
                    &reader.0, &writer, &user.id, &query.0,
                )
                .await
                .into_response();
            }
            "/api/v1/nutrition/recipes/{id}" => {
                return crate::recipe_reads::direct::app_recipe(
                    &reader.0,
                    &writer,
                    &user.id,
                    params.get("id").map(String::as_str).unwrap_or_default(),
                )
                .await
                .into_response();
            }
            "/api/v1/nutrition/foods/{id}" => {
                return provider_detail(
                    reader,
                    user,
                    params.get("id").cloned().unwrap_or_default(),
                )
                .await;
            }
            "/api/v1/nutrition/foods/barcode/{code}" => {
                let code = params.get("code").cloned().unwrap_or_default();
                let cached = crate::food_lookup::mobile::<true>(
                    reader.clone(),
                    user.clone(),
                    Path(code.clone()),
                )
                .await
                .into_response();
                if cached.status() != StatusCode::NO_CONTENT {
                    return cached;
                }
                let Some(db) = writer.0 else { return paused() };
                return match providers::scan_provider(&db, &user.id, &code).await {
                    Ok(id) => crate::food_details::detail(reader, user, Path(id.to_string()))
                        .await
                        .into_response(),
                    Err(err) => lookup_error(err, true),
                };
            }
            _ => {}
        }
    }
    let user_id = user.id.clone();
    let segment = |key: &str| Path(params.get(key).cloned().unwrap_or_default());
    let (action, response) = match path.as_str().trim_start_matches("/api/v1/nutrition/") {
        "foods/{id}" => (
            "nutrition.food",
            crate::food_details::detail(reader, user, segment("id"))
                .await
                .into_response(),
        ),
        "foods/barcode/{code}" => (
            "nutrition.barcode",
            crate::food_lookup::mobile::<false>(reader, user, segment("code"))
                .await
                .into_response(),
        ),
        "recipes" => (
            "nutrition.recipes",
            crate::recipe_reads::recipes(reader, user, query)
                .await
                .into_response(),
        ),
        "recipes/{id}" => (
            "nutrition.recipe",
            crate::recipe_reads::recipe(reader, user, segment("id"))
                .await
                .into_response(),
        ),
        "plan" => (
            "nutrition.plan",
            crate::expenditure::plan_reads::plan(reader, user, query)
                .await
                .into_response(),
        ),
        "expenditure" => (
            "nutrition.expenditure",
            crate::expenditure::expenditure::<false>(reader, user, query)
                .await
                .into_response(),
        ),
        "entries/{id}/picture-candidates" => (
            "nutrition.candidates",
            StatusCode::NO_CONTENT.into_response(),
        ),
        "photo-uploads" => ("nutrition.uploads", StatusCode::NO_CONTENT.into_response()),
        _ => return failed(),
    };
    if response.status() != StatusCode::NO_CONTENT {
        return response;
    }
    let Some(pool) = writer.0 else {
        return paused();
    };
    effects::app(&pool, &user_id, action, json!(params), input).await
}

#[derive(serde::Serialize)]
struct Servings<'a>(#[serde(serialize_with = "crate::mobile_nutrition::servings")] &'a Value);

pub(super) fn food(v: &Value) -> Option<Value> {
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
        "nutrientsPer100Grams":crate::nutrition_day::nutrients(v),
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
        .map_err(|_| failed())?;
    let items: Vec<_> = found.iter().filter_map(food).collect();
    Ok(Json(json!({"items":items,"nextCursor":null,"sources":sources})).into_response())
}

fn checked(reply: Response) -> Response {
    if reply.status() == StatusCode::NO_CONTENT {
        failed()
    } else {
        reply
    }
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
    let missing = || crate::mobile::not_found("Entry not found.");
    let id = id.and_then(parse_uuid).ok_or_else(missing)?;
    let row=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('foodName',food_name,'brand',brand) FROM nutrition_log_entries WHERE id=$1 AND user_id=$2 AND deleted_at IS NULL")
        .bind(id).bind(&user.id).persistent(*crate::database::PREPARE).fetch_optional(&reader.0).await.map_err(|e|crate::ApiError::mobile(e).into_response())?.ok_or_else(missing)?;
    let key = super::nutrition_routes::day::names::view(&row).key;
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
}
