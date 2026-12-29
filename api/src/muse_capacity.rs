//! Clear idle tokens and check the per-person ceiling. Only the authenticated
//! gateway can mint a token after recent sign-in and the hourly limit.
use crate::{database::PREPARE, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::json;
use sqlx::PgPool;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new().route("/api/muse/token", post(capacity))
}

async fn capacity(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    if body.as_ref() != b"{}" {
        return (StatusCode::BAD_REQUEST, Json(json!({"code":"bad_request"}))).into_response();
    }
    let result = sqlx::query_scalar::<_, i32>("SELECT public.kamille_api_muse_capacity($1,$2)")
        .bind(v.user_id)
        .bind(v.operation_id)
        .persistent(*PREPARE)
        .fetch_one(&pool)
        .await;
    match result {
        Ok(n) if n >= 0 => Json(json!({"canCreate":n<20})).into_response(),
        Err(e) if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("K0001") => {
            (StatusCode::CONFLICT, Json(json!({"code":"replay"}))).into_response()
        }
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"code":"internal_error"})),
        )
            .into_response(),
    }
}
