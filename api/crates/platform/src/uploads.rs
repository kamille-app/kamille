//! Files that an account sends. Every PUT is preceded by a durable registry entry, and a
//! picture is only used after its pixels were read and written again. Never publish the
//! address the client can still overwrite.
use crate::{
    contract::{Contract, Repeat},
    database::scalar,
    files,
    input::invalid,
    pictures,
    reply::ApiError,
};
use axum::{
    Json,
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, SecondsFormat, Utc};
use kamille_shared::{auth::User, text::js_trim};
use serde_json::{Map, Value, json};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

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
pub const CHECKING: &str =
    "This is still being checked. Try again in a few seconds. Sometimes it takes two minutes.";

/// Whether `verify` failed because the file is held: by another check, or by this
/// one, which could not let go of it. A repeat is refused until that has ended.
pub fn held(e: &ApiError) -> bool {
    matches!(
        e,
        ApiError::Web(StatusCode::CONFLICT, _) | ApiError::Busy(_, Repeat::CheckFirst)
    )
}

/// One step of an upload, by its name in the database.
pub async fn record(
    db: impl PgExecutor<'_>,
    user: &str,
    id: Uuid,
    action: &str,
    data: Value,
) -> Result<Value, ApiError> {
    scalar::<Option<Value>>("SELECT public.kamille_api_direct_upload($1,$2,$3,$4,$5)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(action)
        .bind(data)
        .fetch_one(db)
        .await
        .map_err(|e| ApiError::database(e, "Failed to save file"))?
        .ok_or_else(missing)
}

pub fn camel(row: Value) -> Value {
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

/// Checks a file that arrived, and keeps a clean copy of it.
pub async fn verify(pool: &PgPool, user: &User, id: Uuid) -> Result<Json<Value>, ApiError> {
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
    let claimed: Value = scalar("SELECT public.kamille_api_upload($1,$2,$3,'claim',$4)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(json!({"etag":lease,"contentType":mime,"sizeBytes":size}))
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
        let variants = variants(pool, &user.id, id, next, &clean)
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

/// The two smaller ones of a picture, each with an entry of its own.
pub async fn variants(
    writer: &PgPool,
    user: &str,
    id: Uuid,
    key: &str,
    clean: &[u8],
) -> Vec<Value> {
    let mut out = Vec::new();
    for (name, side) in [("small", 64), ("medium", 256)] {
        let Ok((bytes, _, _)) = pictures::webp_with_size(clean.to_vec(), side).await else {
            continue;
        };
        let mut data = json!({"size":bytes.len(),"variant":name,"key":key});
        let Ok(row) = record(writer, user, id, "variant", data.clone()).await else {
            continue;
        };
        let Some(variant) = row["key"].as_str() else {
            continue;
        };
        if files::put(variant, "image/webp", bytes).await.is_err() {
            let _ = files::remove(variant).await;
            continue;
        }
        data["id"] = row["id"].clone();
        if let Ok(row) = record(writer, user, id, "promote", data).await {
            out.push(row);
        }
    }
    out
}

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

/// What the app asks for before it sends a picture, checked and ready for the database.
pub fn request(fields: &Map<String, Value>, category: &str, name: &str) -> Result<Value, Response> {
    let Some(mime) = fields
        .get("contentType")
        .and_then(Value::as_str)
        .map(|s| js_trim(s).to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            )
        })
    else {
        return Err(invalid(
            true,
            "contentType",
            "Expected a JPEG, PNG, GIF or WebP picture.",
        ));
    };
    let max = std::env::var("MAX_UPLOAD_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(10)
        .min(10);
    let Some(size) = fields
        .get("sizeBytes")
        .and_then(Value::as_u64)
        .filter(|n| (1..=max * 1048576).contains(n))
    else {
        return Err(invalid(true, "sizeBytes", "Invalid picture size."));
    };
    let Ok(mut data) = files::location() else {
        return Err(unavailable());
    };
    data["category"] = json!(category);
    data["filename"] = json!(name);
    data["slug"] = json!(name);
    data["contentType"] = json!(mime);
    data["sizeBytes"] = json!(size);
    Ok(data)
}

/// Where the app sends that picture, from what the database has saved about it.
pub fn answer(receipt: &Value, mime: &str, size: u64) -> Response {
    let (Some(at), Some(object), Some(id)) = (
        receipt["created"].as_i64(),
        receipt["key"].as_str(),
        receipt["result"]["id"].as_str(),
    ) else {
        return unavailable();
    };
    let Ok(url) = files::presign_put_at(object, mime, size, (at / 1000) as u64, 600) else {
        return unavailable();
    };
    let time = |ms| {
        DateTime::<Utc>::from_timestamp_millis(at + ms)
            .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
    };
    let reply = json!({"id":id,"putUrl":url,"headers":{"Content-Type":mime},"putExpiresAt":time(600000),"useBefore":time(3600000)});
    let mut response = (StatusCode::CREATED, Json(reply)).into_response();
    if receipt["replayed"] == true {
        let headers = response.headers_mut();
        headers.insert("idempotency-replayed", HeaderValue::from_static("true"));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_released_photo_can_be_sent_again_at_once() {
        for (released, repeat) in [(true, Repeat::Safe), (false, Repeat::CheckFirst)] {
            let busy = ApiError::database(sqlx::Error::PoolTimedOut, "Failed");
            let told = unfinished(busy, released);
            assert!(matches!(told, ApiError::Busy(Contract::Web, r) if r == repeat));
            let other = unfinished(files::Error::Unavailable.into(), released);
            assert!(matches!(
                other,
                ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, _)
            ));
        }
    }
}
