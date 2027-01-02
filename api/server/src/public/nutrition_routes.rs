//! Browser-facing nutrition routes. Derive identity and operation IDs here.
//! Only normalized fields from the web schemas reach the restricted writers.
mod custom_foods;
pub(super) mod day;
pub(super) mod entries;
mod fluids;
pub(super) mod food_names;
pub(super) mod food_pictures;
pub(super) mod limits;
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
use kamille_shared::text::fixed;
pub(crate) use providers::food_picture_work;
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(plan::routes())
        .merge(crate::nutrition::routes())
        .merge(providers::routes())
        .merge(custom_foods::routes())
        .merge(day::routes())
        .merge(crate::entry_reads::routes())
        .merge(entries::routes())
        .merge(crate::water::routes())
        .merge(fluids::routes())
        .route("/api/nutrition/week", get(crate::nutrition_stats::week))
        .merge(photos::routes())
        .merge(crate::recipe_sharing::routes())
        .merge(recipes::routes())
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

fn issue(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"code":code,"error":message}))).into_response()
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
