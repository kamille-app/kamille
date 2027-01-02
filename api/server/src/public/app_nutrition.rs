//! What the app asks of nutrition, by part. Request digests cover the original bytes.
//! Command envelopes, generated identifiers and provider jobs are built here.
mod change;
pub(super) mod diary;
pub(super) mod foods;
mod photos;
mod plan;
mod recipes;
use super::{
    Contract, Repeat, Writer, contract, effects::AppInput, input::invalid,
    nutrition_routes::providers,
};
use crate::{User, js_trim, pagination::param, parse_uuid};
use axum::{
    Extension, Json, Router,
    extract::{MatchedPath, Path, Query, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use change::{Change, answer};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(plan::routes())
        .merge(foods::routes())
        .merge(diary::routes())
        .merge(photos::routes())
        .merge(recipes::routes())
}

type Reply = Result<Response, Response>;

fn failed() -> Response {
    Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR)
}
/// A failed step of a change, which still tells when the database was only busy.
fn lost(e: sqlx::Error) -> Response {
    crate::ApiError::mobile(e).into_response()
}
/// The same for a read that the website shares.
fn unread(e: crate::ApiError) -> Response {
    unless_busy(e.into_response())
}
fn unless_busy(response: Response) -> Response {
    if contract::busy(&response).is_some() {
        response
    } else {
        failed()
    }
}
fn paused() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}
