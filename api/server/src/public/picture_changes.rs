//! Public picture changes. Only the owner may read the underlying file row.
//! A stale object cannot be published using evidence from an earlier check.
use super::{Repeat, Writer, files, input::Input, pictures, uploads::camel};
use crate::{ApiError, User, database::PREPARE, parse_uuid};
use axum::{
    Extension, Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/profile/set-picture", post(change::<true>))
        .route("/api/files/toggle-visibility", post(change::<false>))
}
fn stale() -> ApiError {
    ApiError::Web(StatusCode::CONFLICT, "File changed. Please try again.")
}
fn offline() -> ApiError {
    ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "File storage unavailable")
}
fn unreadable() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "The image could not be read.")
}

struct File<'a> {
    pool: &'a PgPool,
    user: &'a str,
    id: Uuid,
}
impl File<'_> {
    async fn record(&self, action: &str, data: Value) -> Result<Value, ApiError> {
        let v = sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_api_picture_change($1,$2,$3,$4,$5)",
        )
        .bind(self.user)
        .bind(Uuid::new_v4())
        .bind(self.id)
        .bind(action)
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(self.pool)
        .await
        // An earlier step can only have replaced the file by a clean copy of the
        // same picture. A repeat goes on from there and sets the same values.
        .map_err(|e| ApiError::database(e, "Could not update picture").repeat(Repeat::Safe))?
        .ok_or_else(|| ApiError::not_found("File not found"))?;
        if v["code"] == "stale" {
            return Err(stale());
        }
        Ok(v)
    }
    async fn clean(&self, row: &Value, hidden: bool) -> Result<Value, ApiError> {
        let key = row["key"].as_str().ok_or_else(offline)?;
        if files::location()?["bucket"] != row["bucket"] {
            return Err(offline());
        }
        let raw = files::download(key, 32 * 1024 * 1024).await?;
        let (bytes, extension, unchanged) = clean_bytes(raw).await?;
        if !hidden && unchanged {
            return Ok(row["snapshot"].clone());
        }
        let stage = self
            .record(
                "stage",
                json!({"snapshot":row["snapshot"],"size":bytes.len(),"extension":extension}),
            )
            .await?;
        let next = stage["key"].as_str().ok_or_else(stale)?;
        files::put(next, &format!("image/{extension}"), bytes.clone()).await?;
        let fresh = self
            .record(
                "rotate",
                json!({"snapshot":row["snapshot"],"stage":stage["id"]}),
            )
            .await?;
        files::variants(self.pool, self.user, self.id, next, &bytes).await;
        Ok(fresh["snapshot"].clone())
    }
    // The committed 'next' reservation is also consumed by finishMoves if
    // storage is unavailable or the caller disconnects during this attempt.
    async fn move_hidden(&self) -> Result<(), ApiError> {
        let row = self.record("lookup", json!({})).await?;
        if row["public"] == false && row["move"] == true {
            self.clean(&row, true).await?;
        }
        Ok(())
    }
}

// A WebP made from pixels must not be lossy-encoded again when hiding it.
// Reject a metadata chunk, inconsistent lengths, or any trailing bytes.
pub(super) async fn prepared(
    pool: &PgPool,
    user: &str,
    id: Uuid,
    show: bool,
) -> Result<Value, ApiError> {
    let file = File { pool, user, id };
    let row = file.record("lookup", json!({})).await?;
    if show {
        file.clean(&row, false).await
    } else {
        Ok(row["snapshot"].clone())
    }
}

pub(super) async fn hide(pool: &PgPool, user: &str, ids: &Value) {
    for id in ids
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().and_then(parse_uuid))
    {
        let _ = File { pool, user, id }.move_hidden().await;
    }
}

fn pixels_only(bytes: &[u8]) -> bool {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WEBP") {
        return false;
    }
    let length = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    if length(4) != bytes.len() - 8 {
        return false;
    }
    let mut at = 12;
    let mut frame = false;
    while at + 8 <= bytes.len() {
        match &bytes[at..at + 4] {
            b"VP8 " | b"VP8L" => frame = true,
            b"VP8X" | b"ALPH" => {}
            _ => return false,
        }
        let size = length(at + 4);
        at += 8 + size + (size % 2);
    }
    at == bytes.len() && frame
}

fn owner_file(mut row: Value) -> Value {
    const FIELDS: &[&str] = &[
        "id",
        "user_id",
        "provider",
        "bucket",
        "region",
        "key",
        "folder",
        "filename",
        "extension",
        "content_type",
        "size_bytes",
        "etag",
        "checksum_sha256",
        "storage_class",
        "encryption",
        "cache_control",
        "content_disposition",
        "is_public",
        "source",
        "status",
        "s3_uri",
        "http_url",
        "cdn_url",
        "deleted_at",
        "deleted_reason",
        "created_at",
        "updated_at",
    ];
    if let Some(obj) = row.as_object_mut() {
        obj.retain(|name, _| FIELDS.contains(&name.as_str()));
    }
    camel(row)
}

async fn change<const PROFILE: bool>(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Result<Response, ApiError> {
    let pool = writer.0.as_ref().ok_or_else(offline)?;
    let bad = || {
        ApiError::Web(
            StatusCode::BAD_REQUEST,
            if PROFILE {
                "Invalid request data"
            } else {
                "Invalid request payload"
            },
        )
    };
    let id = input
        .fields
        .get("fileId")
        .and_then(Value::as_str)
        .and_then(parse_uuid)
        .ok_or_else(bad)?;
    let (show, keep) = if PROFILE {
        let visible = match input.fields.get("visibility") {
            Some(v) if v == "public" => true,
            Some(v) if v != "private" => return Err(bad()),
            _ => false,
        };
        let keep = match input.fields.get("keepCurrent") {
            Some(value) => value.as_bool().ok_or_else(bad)?,
            None => false,
        };
        (visible, keep)
    } else {
        (
            input
                .fields
                .get("isPublic")
                .and_then(Value::as_bool)
                .ok_or_else(bad)?,
            false,
        )
    };
    let file = File {
        pool,
        user: &user.id,
        id,
    };
    let row = file.record("lookup", json!({})).await?;
    let image = row["mime"]
        .as_str()
        .is_some_and(|s| s.starts_with("image/"));
    if PROFILE && !image {
        return Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "File must be an image",
        ));
    }
    if (PROFILE || show) && row["status"] != "verified" {
        let status = row["status"].as_str().unwrap_or_default();
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"error":format!("File is not verified. Current status: {status}")})),
        )
            .into_response());
    }
    let snapshot = if image && (keep || show) {
        file.clean(&row, false).await?
    } else {
        row["snapshot"].clone()
    };
    let reply = file
        .record(
            if PROFILE { "profile" } else { "visibility" },
            json!({"snapshot":snapshot,"show":show,"keep":keep}),
        )
        .await?;
    hide(pool, &user.id, &reply["hidden"]).await;
    let mut out = json!({"file":owner_file(reply["file"].clone())});
    if PROFILE {
        let mut pic = reply["profile"].clone();
        if let Some(obj) = pic.as_object_mut() {
            obj.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "id" | "user_id"
                        | "file_id"
                        | "active"
                        | "visibility"
                        | "created_at"
                        | "updated_at"
                )
            })
        }
        out["profilePicture"] = camel(pic);
    }
    Ok(Json(out).into_response())
}
pub(super) async fn clean_bytes(raw: Vec<u8>) -> Result<(Vec<u8>, &'static str, bool), ApiError> {
    if raw.starts_with(b"GIF87a") || raw.starts_with(b"GIF89a") {
        let stripped = pictures::clean_gif(&raw).ok_or_else(unreadable)?;
        let unchanged = stripped == raw;
        Ok((stripped, "gif", unchanged))
    } else if pixels_only(&raw) {
        Ok((raw, "webp", true))
    } else {
        Ok((pictures::webp_with_size(raw, 2048).await?.0, "webp", false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owner_fields_are_explicit() {
        let output = owner_file(json!({"id":"owned","user_id":"me","future_secret":"hidden"}));
        assert_eq!(output, json!({"id":"owned","userId":"me"}));
    }
    #[tokio::test]
    async fn webp_bounds_and_unknown_chunks_require_reencoding() {
        let mut raw = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(16, 16)
            .write_to(&mut raw, image::ImageFormat::Png)
            .unwrap();
        let (mut bytes, _, _) = pictures::webp_with_size(raw.into_inner(), 16)
            .await
            .ok()
            .unwrap();
        assert!(pixels_only(&bytes));
        assert!(!pixels_only(&bytes[..bytes.len() - 1]));
        bytes.extend_from_slice(b"EXIF\x04\x00\x00\x00test");
        assert!(!pixels_only(&bytes));
        let size = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        assert!(!pixels_only(&bytes));
    }
}
