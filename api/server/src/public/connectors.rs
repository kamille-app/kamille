//! The plaintext token exists only here, and only for the mint response.
use super::{SignIn, Writer, bootstrap::Account, input::Input};
use crate::{ApiError, User, database::PREPARE, nutrition::js_trim, parse_uuid};
use axum::{
    Extension, Json, Router,
    extract::State,
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::{delete, get},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{RngCore, rngs::OsRng};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/muse/token", get(list).post(mint).delete(revoke))
        .route("/api/oauth/grants", delete(revoke))
}
fn bad() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}
fn unavailable() -> ApiError {
    ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "Connectors unavailable")
}
fn db(e: sqlx::Error) -> ApiError {
    ApiError::database(e, "Could not update connectors")
}

async fn list(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    sqlx::query_scalar::<_, i32>("SELECT public.kamille_api_muse_capacity($1,$2)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .persistent(*PREPARE)
        .fetch_one(writer)
        .await
        .map_err(db)?;
    crate::about::tokens::<true>(State(pool), Extension(user)).await
}

async fn mint(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Extension(sign): Extension<SignIn>,
    Extension(Account(me)): Extension<Account>,
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    let raw = js_trim(std::str::from_utf8(&body).map_err(|_| bad())?);
    let data = if raw.is_empty() {
        json!({})
    } else {
        serde_json::from_str::<Value>(raw)
            .map_err(|_| ApiError::Web(StatusCode::BAD_REQUEST, "Invalid JSON"))?
    };
    let label = data
        .as_object()
        .ok_or_else(bad)?
        .get("label")
        .map(|v| {
            v.as_str()
                .map(js_trim)
                .filter(|s| !s.contains('\0') && (1..=80).contains(&s.encode_utf16().count()))
                .ok_or_else(bad)
        })
        .transpose()?;
    let reauth = || {
        (StatusCode::FORBIDDEN,Json(json!({"error":"Sign in again to create a token.","code":"reauth_required","account":{"userId":user.id,"email":me["email"]}}))).into_response()
    };
    if sign.until <= chrono::Utc::now().timestamp_millis() {
        return Ok(reauth());
    }
    let mut secret = [0u8; 32];
    OsRng
        .try_fill_bytes(&mut secret)
        .map_err(|_| unavailable())?;
    let token = format!("kml_muse_{}", URL_SAFE_NO_PAD.encode(secret));
    let hash = hex::encode(Sha256::digest(token.as_bytes()));
    let result: Value = sqlx::query_scalar("SELECT public.kamille_api_issue_muse($1,$2,$3,$4,$5)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(&sign.id)
        .bind(hash)
        .bind(label)
        .persistent(*PREPARE)
        .fetch_one(writer.0.as_ref().ok_or_else(unavailable)?)
        .await
        .map_err(db)?;
    match result["code"].as_str(){
        Some("reauth_required")=>Ok(reauth()),
        Some("capacity")=>Err(ApiError::Web(StatusCode::CONFLICT,"You have 20 active tokens. Revoke one before creating another.")),
        Some("limited")=>{
            let wait=result["retryAfter"].as_u64().unwrap_or(3600);
            Ok((StatusCode::TOO_MANY_REQUESTS,[(header::RETRY_AFTER,wait.to_string())],Json(json!({"error":"Too many new tokens. Try again later.","retryAfter":wait}))).into_response())
        },
        None if result["id"].is_string()=>Ok((StatusCode::CREATED,Json(json!({"id":result["id"],"createdAt":result["createdAt"],"token":token,"message":"Store this token now. Kamille will not show it again."}))).into_response()),
        _=>Err(unavailable())
    }
}
async fn revoke(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    input: Input<false>,
) -> Result<Json<Value>, ApiError> {
    let id = input
        .fields
        .get("id")
        .and_then(Value::as_str)
        .and_then(parse_uuid)
        .ok_or_else(bad)?;
    let (kind, message) = if uri.path() == "/api/muse/token" {
        ("muse", "Token not found")
    } else {
        ("oauth", "Not found")
    };
    let result: Value = sqlx::query_scalar("SELECT public.kamille_api_web_removal($1,$2,$3,$4)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(kind)
        .bind(id)
        .persistent(*PREPARE)
        .fetch_one(writer.0.as_ref().ok_or_else(unavailable)?)
        .await
        .map_err(db)?;
    if result["code"] == "not_found" {
        return Err(ApiError::not_found(message));
    }
    if result["id"] != id.to_string() {
        return Err(unavailable());
    }
    Ok(Json(result))
}
