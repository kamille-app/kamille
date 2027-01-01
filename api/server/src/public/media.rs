//! The web API owns authentication, validation and all shelf writes. Remote
//! catalogue requests and import processing are typed jobs for the worker.
mod books;
pub(super) mod imports;
mod jobs;
pub(super) mod preview;
pub(super) mod screens;
mod watch;
use super::{Contract, Repeat, Writer, contract, input::Input};
use crate::{
    ApiError, User, book_connection::HardcoverContext, catalog_search, database::PREPARE,
    import_states, js_trim, pagination::param, parse_uuid, web_watching,
};
use axum::{
    Extension, Json, Router,
    extract::{FromRequest, Request, State},
    http::{Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use kamille_api::jobs::{book_catalogue, screen_catalogue};
use kamille_platform::{
    catalogue,
    files::{self, FileStore},
    media_jobs, settings,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(crate::reading::routes())
        .merge(crate::watching::routes())
        .merge(web_watching::routes())
        .merge(crate::film_credits::routes())
        .route("/api/watching/titles/{id}", get(crate::top_picks::title))
        .route("/api/reading/search", get(catalog_search::search))
        .route("/api/reading/catalog", get(catalog_search::catalog))
        .route("/api/watching/search", get(catalog_search::screens))
        .route("/api/reading/imports", get(import_states::current::<true>))
        .route(
            "/api/reading/imports/{id}",
            get(import_states::detail::<true>),
        )
        .route(
            "/api/watching/imports",
            get(import_states::current::<false>),
        )
        .route(
            "/api/watching/imports/{id}",
            get(import_states::detail::<false>),
        )
        .route_layer(middleware::from_fn(jobs::handoff))
        .merge(imports::routes())
        .merge(books::routes())
        .merge(watch::routes())
}

pub(super) fn context() -> HardcoverContext {
    HardcoverContext {
        configured: super::integrations::configured("hardcover"),
        catalog: settings::hardcover_catalog().is_some(),
    }
}
fn invalid() -> Response {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data").into_response()
}
fn unavailable() -> Response {
    ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "Media service unavailable").into_response()
}
/// For a statement that comes before a change, or is the change. So a busy
/// database saved nothing.
fn database(e: sqlx::Error) -> Response {
    let failed = ApiError::database(e, "Failed to update media");
    failed.repeat(Repeat::Safe).into_response()
}
/// The change is saved and only its answer cannot be read. These routes have no
/// key, so a repeat could save it twice.
fn saved(e: ApiError) -> Response {
    e.repeat(Repeat::CheckFirst).into_response()
}
fn positive(v: &Value) -> Option<i32> {
    i32::try_from(v.as_i64()?).ok().filter(|x| *x > 0)
}

fn message(status: StatusCode, text: &'static str) -> Response {
    ApiError::Web(status, text).into_response()
}
fn bad(text: &'static str) -> Response {
    message(StatusCode::BAD_REQUEST, text)
}
fn missing(text: &'static str) -> Response {
    ApiError::not_found(text).into_response()
}
fn version_conflict() -> Response {
    message(
        StatusCode::CONFLICT,
        "This changed since you loaded it. Refresh and try again.",
    )
}
fn hidden() -> Response {
    message(
        StatusCode::CONFLICT,
        "An admin hid this post, so it stays private until an admin lifts that",
    )
}
fn deletion(uri: &axum::http::Uri) -> Result<Value, Response> {
    let axum::extract::Query(params) =
        axum::extract::Query::<Vec<(String, String)>>::try_from_uri(uri).map_err(|_| invalid())?;
    Ok(
        if let Some(raw) = param(&params, "version").filter(|s| !s.is_empty()) {
            let n = crate::query_number(raw);
            if n.fract() != 0. || !(1.0..=i32::MAX as f64).contains(&n) {
                return Err(version_conflict());
            }
            json!({"expectedVersion":n as i32})
        } else {
            json!({})
        },
    )
}
fn date(v: &Value) -> Option<chrono::NaiveDate> {
    let text = v.as_str()?;
    let day = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    (text.len() == 10 && day.to_string() == text && text >= "0100-01-01").then_some(day)
}
fn visibility(v: &Value) -> bool {
    matches!(v.as_str(), Some("public" | "followers" | "private"))
}
fn trimmed(v: &Value, min: usize, max: usize) -> Option<Value> {
    let text = js_trim(v.as_str()?);
    (min..=max)
        .contains(&text.encode_utf16().count())
        .then(|| json!(text))
}
fn fields(v: &Value, names: &str) -> Value {
    Value::Object(
        names
            .split_ascii_whitespace()
            .filter_map(|k| Some((k.to_owned(), v.get(k)?.clone())))
            .collect(),
    )
}
async fn day(reader: &PgPool, user: &str) -> Result<chrono::NaiveDate, Response> {
    super::account_day(reader, user)
        .await
        .map_err(|e| e.repeat(Repeat::Safe).into_response())
}
