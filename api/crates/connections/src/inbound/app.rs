//! The routes of the app. The pages for books and fitness have addresses of their own.
use super::{connections::connections, history::page};
use crate::{
    core::history::{Search, View, wrong_field},
    service::Asked,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use kamille_platform::{
    contract::{Contract, Repeat},
    input::{AppInput, invalid},
    reply::{ApiError, not_found},
    request::Writer,
};
use kamille_shared::auth::User;
use serde_json::json;
use sqlx::PgPool;

type Params = Vec<(String, String)>;

pub fn app_routes(asked: Asked) -> Router<PgPool> {
    Router::new()
        .route("/api/v1/connections", get(list))
        .route("/api/v1/fitness/connections", get(of_fitness))
        .layer(Extension(asked))
        .route("/api/v1/connections/syncs", get(all))
        .route("/api/v1/books/syncs", get(books))
        .route("/api/v1/fitness/connections/{service}/syncs", get(fitness))
}

async fn list(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(asked): Extension<Asked>,
    _: AppInput<false, false>,
) -> Result<Response, ApiError> {
    let Some(writer) = writer else {
        return Ok(Contract::App.error(StatusCode::SERVICE_UNAVAILABLE));
    };
    let items = connections(&reader, &writer, &user.id, &[], &asked).await?;
    Ok(Json(json!({"items":items,"nextCursor":null})).into_response())
}

async fn of_fitness(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(asked): Extension<Asked>,
) -> Result<Response, ApiError> {
    const SERVICES: [&str; 3] = ["hevy", "strava", "whoop"];
    let Some(writer) = writer else {
        return Ok(Contract::App.error(StatusCode::SERVICE_UNAVAILABLE));
    };
    let rows = connections(&reader, &writer, &user.id, &SERVICES, &asked).await?;
    let items = SERVICES
        .into_iter()
        .filter_map(|s| rows.iter().find(|v| v["service"] == s))
        .collect::<Vec<_>>();
    Ok(Json(json!({"items":items,"nextCursor":null})).into_response())
}

async fn all(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
    _: AppInput<false, false>,
) -> Result<Response, ApiError> {
    const WRONG: &str = "Invalid sync history query";
    if let Some(field) = wrong_field(&params) {
        return Ok(invalid(true, field, WRONG));
    }
    let search = Search::read(&params, View::App);
    let search = search.ok_or(ApiError::Web(StatusCode::BAD_REQUEST, WRONG))?;
    let page = page(&pool, &user.id, &search, View::App).await;
    Ok(Json(page.map_err(ApiError::mobile)?).into_response())
}

/// Only this one says that a repeat is safe while the database is busy.
async fn books(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let page = one_service(&pool, &user.id, params, "hardcover").await;
    page.map_err(|e| e.repeat(Repeat::Safe))
}

async fn fitness(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(service): Path<String>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    if !matches!(service.as_str(), "hevy" | "strava" | "whoop") {
        return Ok(not_found("There is no such connection."));
    }
    one_service(&pool, &user.id, params, &service).await
}

/// The service of the address counts, whatever the query says.
async fn one_service(
    pool: &PgPool,
    user: &str,
    mut params: Params,
    service: &str,
) -> Result<Response, ApiError> {
    params.retain(|(key, _)| key != "service");
    params.push(("service".into(), service.into()));
    if let Some(field) = wrong_field(&params) {
        let why = match field {
            "limit" => "limit must be from 1 to 100",
            "cursor" => "cursor must be a nextCursor from this list",
            _ => "include must be changes or all",
        };
        return Ok(invalid(true, field, why));
    }
    let search = Search::read(&params, View::OneService).ok_or(ApiError::Mobile)?;
    let page = page(pool, user, &search, View::OneService).await;
    Ok(Json(page.map_err(ApiError::mobile)?).into_response())
}
