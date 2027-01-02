//! What an account watched in a year.
use super::failure;
use crate::{core::statistics::stats_year, outbound::statistics};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Datelike, Utc};
use kamille_platform::reply::ApiError;
use kamille_shared::auth::User;
use serde_json::json;
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/watching/stats", get(stats))
}

async fn stats(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let year = match stats_year(&params, Utc::now().year()) {
        Ok(year) => year,
        Err(errors) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": "Invalid request payload",
                    "details": { "formErrors": [], "fieldErrors": { "year": errors } },
                })),
            )
                .into_response());
        }
    };

    let totals = statistics::year_totals(&pool, &user.id, year)
        .await
        .map_err(|e| failure(e, "Failed to load watching stats"))?;
    Ok(Json(totals.response(year)).into_response())
}
