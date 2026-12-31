//! The shared reads return a 204 on first use. These routes then create an
//! Inbox through the writer only when the reader found none.
use super::Writer;
use crate::{ApiError, User, task_index, task_views};
use axum::{
    Extension, Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

pub(super) async fn ensure_inbox(writer: Writer, user: &User) -> Result<Uuid, ApiError> {
    let pool = writer.0.ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Could not create the Inbox",
    ))?;
    sqlx::query_scalar("SELECT public.kamille_api_ensure_inbox($1, $2)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .persistent(*crate::database::PREPARE)
        .fetch_one(&pool)
        .await
        .map_err(|error| ApiError::database(error, "Could not create the Inbox"))
}

pub(super) async fn projects(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
) -> Result<Response, ApiError> {
    if let Some(data) = task_views::load_projects(&pool, &user).await? {
        return Ok(data.into_response());
    }
    ensure_inbox(writer, &user).await?;
    task_views::load_projects(&pool, &user)
        .await?
        .map(IntoResponse::into_response)
        .ok_or(ApiError::Web(
            StatusCode::SERVICE_UNAVAILABLE,
            "Could not load the Inbox",
        ))
}

pub(super) async fn list(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let (view, completed) = match task_index::web_query(&params) {
        Ok(valid) => valid,
        Err((field, message)) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": "Invalid request payload",
                    "details": { "formErrors": [], "fieldErrors": { (field): [message] } }
                })),
            )
                .into_response());
        }
    };
    if let Some(data) = task_index::load_list(&pool, &user, view, completed).await? {
        return Ok(data.into_response());
    }
    let id = ensure_inbox(writer, &user).await?;
    task_index::load_list(&pool, &user, task_index::View::Project(id), completed)
        .await?
        .map(IntoResponse::into_response)
        .ok_or(ApiError::Web(
            StatusCode::SERVICE_UNAVAILABLE,
            "Could not load the Inbox",
        ))
}
