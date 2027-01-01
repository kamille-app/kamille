//! Reserve a private, temporary address. Never publish the address the client
//! can still overwrite. Every PUT is preceded by a durable registry entry.
use super::{Repeat, Writer, files, input::Input, pictures};
use crate::{ApiError, User, database::PREPARE};
use axum::{
    Extension, Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::{SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/uploads/presign", post(reserve))
        .route("/api/uploads/complete", post(complete))
}

fn rejected() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}
fn missing() -> ApiError {
    ApiError::not_found("File not found")
}
fn stale() -> ApiError {
    ApiError::Web(StatusCode::CONFLICT, "This upload is no longer pending")
}
fn processing() -> ApiError {
    ApiError::Web(
        StatusCode::CONFLICT,
        "This photo is still being saved. Try again in two minutes.",
    )
}
/// For the app, while another check of the file holds it.
pub(super) const CHECKING: &str =
    "This is still being checked. Try again in a few seconds. Sometimes it takes two minutes.";

/// Whether `verify` failed because the file is held: by another check, or by this
/// one, which could not let go of it. A repeat is refused until that has ended.
pub(super) fn held(e: &ApiError) -> bool {
    matches!(
        e,
        ApiError::Web(StatusCode::CONFLICT, _) | ApiError::Busy(_, Repeat::CheckFirst)
    )
}
fn offline() -> ApiError {
    ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "The photo could not be saved. Try again.",
    )
}

pub(super) async fn record(
    db: impl PgExecutor<'_>,
    user: &str,
    id: Uuid,
    action: &str,
    data: Value,
) -> Result<Value, ApiError> {
    sqlx::query_scalar::<_, Option<Value>>(
        "SELECT public.kamille_api_direct_upload($1,$2,$3,$4,$5)",
    )
    .bind(user)
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(action)
    .bind(data)
    .persistent(*PREPARE)
    .fetch_one(db)
    .await
    .map_err(|e| ApiError::database(e, "Failed to save file"))?
    .ok_or_else(missing)
}

pub(super) fn camel(row: Value) -> Value {
    let mut out = json!({});
    if let Some(fields) = row.as_object() {
        for (k, v) in fields {
            let mut name = String::new();
            let mut upper = false;
            for ch in k.chars() {
                if ch == '_' {
                    upper = true;
                } else if upper {
                    name.push(ch.to_ascii_uppercase());
                    upper = false;
                } else {
                    name.push(ch);
                }
            }
            out[name] = if k.ends_with("_at") && v.is_string() {
                json!(format!("{}Z", v.as_str().unwrap()))
            } else {
                v.clone()
            };
        }
    }
    out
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
        .map_err(|e| e.repeat(Repeat::Safe))?;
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
    verify(pool, &user, id).await
}

pub(super) async fn verify(pool: &PgPool, user: &User, id: Uuid) -> Result<Json<Value>, ApiError> {
    let f = record(pool, &user.id, id, "lookup", json!({}))
        .await
        .map_err(|e| e.repeat(Repeat::Safe))?;
    // Another request holds it, or one that ended could not let go of it.
    if f["status"] == "uploaded" && f["pending"] != true {
        return Err(processing());
    }
    if f["pending"] != true {
        return Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "File is not in pending status",
        ));
    }
    let key = f["key"].as_str().ok_or_else(missing)?;
    let (size, mime) = files::head(key).await?.ok_or_else(missing)?;
    if size > 10485760 || f["sizeBytes"] != size || f["contentType"] != mime {
        return Err(rejected());
    }
    // A fresh token in the temporary ETag field fences off a timed-out upload.
    let lease = Uuid::new_v4();
    let claimed: Value =
        sqlx::query_scalar("SELECT public.kamille_api_upload($1,$2,$3,'claim',$4)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(id)
            .bind(json!({"etag":lease,"contentType":mime,"sizeBytes":size}))
            .persistent(*PREPARE)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::database(e, "Failed to claim upload").repeat(Repeat::Safe))?;
    if claimed["claimed"] != true {
        return Err(stale());
    }
    let save = async {
        let bytes = files::download(key, size as usize).await?;
        if bytes.len() != size as usize {
            return Err(rejected());
        }
        let (clean, ext) = if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            (pictures::clean_gif(&bytes).ok_or_else(rejected)?, "gif")
        } else {
            (pictures::webp_with_size(bytes, 2048).await?.0, "webp")
        };
        let stage = record(
            pool,
            &user.id,
            id,
            "stage",
            json!({"key":key,"lease":lease,"extension":ext,"size":clean.len()}),
        )
        .await?;
        let next = stage["key"].as_str().ok_or_else(stale)?;
        files::put(next, &format!("image/{ext}"), clean.clone()).await?;
        let saved = record(
            pool,
            &user.id,
            id,
            "finish",
            json!({"key":key,"lease":lease,"stage":stage["id"]}),
        )
        .await?;
        let variants = files::variants(pool, &user.id, id, next, &clean)
            .await
            .into_iter()
            .map(camel)
            .collect::<Vec<_>>();
        Ok(Json(json!({"file":camel(saved),"variants":variants})))
    }
    .await;
    let Err(e) = save else {
        return save;
    };
    let action = if matches!(e, ApiError::Web(StatusCode::BAD_REQUEST, _)) {
        "reject"
    } else {
        "release"
    };
    let ended = record(pool, &user.id, id, action, json!({"key":key,"lease":lease})).await;
    Err(unfinished(e, ended.is_ok()))
}

/// The photo was claimed before the database was busy. Once it is `released`,
/// it is as it was. Otherwise a repeat is refused for two minutes.
fn unfinished(e: ApiError, released: bool) -> ApiError {
    e.repeat(if released {
        Repeat::Safe
    } else {
        Repeat::CheckFirst
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::Contract;

    #[test]
    fn only_a_released_photo_can_be_sent_again_at_once() {
        for (released, repeat) in [(true, Repeat::Safe), (false, Repeat::CheckFirst)] {
            let busy = ApiError::database(sqlx::Error::PoolTimedOut, "Failed");
            let told = unfinished(busy, released);
            assert!(matches!(told, ApiError::Busy(Contract::Web, r) if r == repeat));
            let other = unfinished(offline(), released);
            assert!(matches!(
                other,
                ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, _)
            ));
        }
    }
}
