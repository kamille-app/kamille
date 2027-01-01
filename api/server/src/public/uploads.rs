//! The uploads of the website. They start with a private, temporary address.
use super::{Repeat, Writer, input::Input};
use crate::{ApiError, User};
use axum::{
    Extension, Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::{SecondsFormat, Utc};
use kamille_platform::{
    files,
    uploads::{record, verify},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/uploads/presign", post(reserve))
        .route("/api/uploads/complete", post(complete))
}

fn rejected() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}
fn offline() -> ApiError {
    ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "The photo could not be saved. Try again.",
    )
}

async fn reserve(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Result<Response, ApiError> {
    let pool = writer.0.as_ref().ok_or_else(offline)?;
    let get = |k: &str| {
        input
            .fields
            .get(k)
            .and_then(Value::as_str)
            .ok_or_else(rejected)
    };
    let mime = get("contentType")?;
    let category = get("category")?;
    let name = get("filename")?;
    let size = input
        .fields
        .get("sizeBytes")
        .and_then(Value::as_u64)
        .ok_or_else(rejected)?;
    let max = std::env::var("MAX_UPLOAD_MB")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(10)
        .min(10);
    if !(1..=max * 1024 * 1024).contains(&size)
        || name.len() > 512
        || !matches!(
            mime,
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        )
        || !matches!(category, "profile" | "general" | "integration" | "progress")
    {
        return Err(rejected());
    }
    let base = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let slug = base
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    let id = Uuid::new_v4();
    let mut meta = files::location()?;
    meta.as_object_mut().unwrap().extend(json!({"category":category,"filename":name,"slug":slug,"contentType":mime,"sizeBytes":size}).as_object().unwrap().clone());
    let file = record(pool, &user.id, id, "reserve", meta)
        .await
        .map_err(|e| ApiError::from(e).repeat(Repeat::Safe))?;
    if file["code"] == "unexecuted" {
        return Ok(super::Contract::Web.limited(3600));
    }
    let key = file["key"].as_str().ok_or_else(offline)?;
    let signed = files::presign_put(key, mime, size, 600)?;
    let expiry =
        (Utc::now() + chrono::Duration::seconds(600)).to_rfc3339_opts(SecondsFormat::Millis, true);
    Ok(Json(json!({"fileId":id,"key":key,"putUrl":signed,"expiresAt":expiry,"httpUrl":file["httpUrl"],"cdnUrl":file["cdnUrl"],"s3Uri":file["s3Uri"]})).into_response())
}

async fn complete(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Result<Json<Value>, ApiError> {
    let pool = writer.0.as_ref().ok_or_else(offline)?;
    let id = input
        .fields
        .get("fileId")
        .and_then(Value::as_str)
        .and_then(crate::parse_uuid)
        .ok_or_else(rejected)?;
    Ok(Json(verify(pool, &user, id).await?))
}
