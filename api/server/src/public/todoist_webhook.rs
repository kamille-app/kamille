//! Todoist says here that something has changed. It has no sign-in: the signature is the check.
use super::Writer;
use crate::{ApiError, database::PREPARE};
use axum::{
    Extension, Json, Router,
    body::to_bytes,
    extract::{Request, State},
    http::StatusCode,
    routing::post,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use kamille_platform::{
    effects::{self, Effect},
    settings,
};
use ring::hmac;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

/// Outside the sign-in, and without the limits of a person's reads.
pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/integrations/todoist/webhook", post(changed))
}

fn db(error: sqlx::Error) -> ApiError {
    ApiError::database(error, "Try again")
}

async fn changed(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    req: Request,
) -> Result<Json<Value>, ApiError> {
    let secret = settings::read("TODOIST_CLIENT_SECRET").ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Todoist is not configured",
    ))?;
    let invalid = || ApiError::Web(StatusCode::UNAUTHORIZED, "Invalid signature");
    let bad = || ApiError::Web(StatusCode::BAD_REQUEST, "Invalid payload");
    let mut headers = req.headers().get_all("x-todoist-hmac-sha256").iter();
    let sig = headers
        .next()
        .and_then(|v| v.to_str().ok())
        .filter(|_| headers.next().is_none())
        .and_then(|s| STANDARD.decode(s.trim()).ok())
        .ok_or_else(invalid)?;
    let bytes = to_bytes(req.into_body(), 262144)
        .await
        .map_err(|_| ApiError::Web(StatusCode::PAYLOAD_TOO_LARGE, "Request too large"))?;
    hmac::verify(
        &hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
        &bytes,
        &sig,
    )
    .map_err(|_| invalid())?;
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| bad())?;
    if data["event_name"].as_str().is_none_or(str::is_empty) {
        return Err(bad());
    }
    let id = match &data["user_id"] {
        Value::String(v) if !v.is_empty() => v.clone(),
        v if v.is_i64() => v.to_string(),
        _ => return Err(bad()),
    };
    let user = sqlx::query_scalar::<_, String>(
        "SELECT user_id FROM public.kamille_api_todoist_webhook WHERE external_digest=$1 LIMIT 1",
    )
    .bind(format!("{:x}", Sha256::digest(id)))
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(db)?;
    if let Some(id) = user {
        let writer = writer.0.as_ref().ok_or(ApiError::Web(
            StatusCode::SERVICE_UNAVAILABLE,
            "Temporarily unavailable.",
        ))?;
        effects::queue(writer, &id, Effect::TodoistChanged)
            .await
            .map_err(db)?;
    }
    Ok(Json(json!({"status":"received"})))
}
