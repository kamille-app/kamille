//! The gateway checks the object before claiming it. No object credentials,
//! signed URLs or permission to publish a file cross this boundary.
use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/uploads/presign", post(write))
        .route("/api/uploads/complete", post(write))
        .route(
            "/api/v1/fitness/photo-uploads/{id}/complete",
            post(app_claim),
        )
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reservation {
    id: String,
    size_bytes: u32,
    content_type: String,
    day: String,
    bucket: String,
    region: String,
    http_base: String,
    cdn_base: Option<String>,
    category: String,
    filename: String,
    slug: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Claim {
    id: String,
    size_bytes: u32,
    content_type: String,
    etag: Option<String>,
}

// The app names the upload in the address. It must be the one that is claimed.
async fn app_claim(
    pool: State<PgPool>,
    verified: Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    if !claims_path(uri.path(), &body) {
        return failure(Some("22023"));
    }
    let uri = Uri::from_static("/api/uploads/complete");
    write(pool, verified, uri, body).await
}

fn claims_path(path: &str, bytes: &[u8]) -> bool {
    let id = path
        .strip_prefix("/api/v1/fitness/photo-uploads/")
        .and_then(|s| s.strip_suffix("/complete"))
        .and_then(parse_uuid);
    id.is_some() && command("/api/uploads/complete", bytes).map(|c| c.0) == id
}

/// What the app reserves for a progress photo is checked as on the website.
pub(crate) fn reservation(bytes: &[u8]) -> Option<(Uuid, Value)> {
    let (id, _, data) = command("/api/uploads/presign", bytes)?;
    (data["category"] == "progress").then_some((id, data))
}

pub(crate) fn command(path: &str, bytes: &[u8]) -> Option<(Uuid, &'static str, Value)> {
    let (action, mut data) = match path {
        "/api/uploads/presign" => {
            let request: Reservation = serde_json::from_slice(bytes).ok()?;
            if request.day.contains('-')
                || crate::training_week::web_date(&request.day.replace('/', "-")).is_err()
                || !matches!(
                    request.category.as_str(),
                    "profile" | "progress" | "general" | "integration"
                )
                || request.filename.len() > 512
                || request.slug.len() > 512
                || !request
                    .slug
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return None;
            }
            ("reserve", serde_json::to_value(request).ok()?)
        }
        "/api/uploads/complete" => {
            let request: Claim = serde_json::from_slice(bytes).ok()?;
            if request.etag.as_ref().is_some_and(|s| s.len() > 256) {
                return None;
            }
            ("claim", serde_json::to_value(request).ok()?)
        }
        _ => return None,
    };
    if data != serde_json::from_slice::<Value>(bytes).ok()?
        || !(1..=10485760).contains(&data["sizeBytes"].as_u64()?)
        || !matches!(
            data["contentType"].as_str()?,
            "image/jpeg" | "image/png" | "image/webp" | "image/gif"
        )
    {
        return None;
    }
    let id = parse_uuid(data.as_object_mut()?.remove("id")?.as_str()?)?;
    Some((id, action, data))
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "upload write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some((id, action, data)) = command(uri.path(), &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_upload($1,$2,$3,$4,$5)")
        .bind(verified.user_id)
        .bind(verified.operation_id)
        .bind(id)
        .bind(action)
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await;
    let reply = match result {
        Ok(value)
            if action == "claim"
                && value == json!({"id":id,"claimed":value["claimed"].as_bool()})
                && value["claimed"].is_boolean() =>
        {
            Json(value).into_response()
        }
        Ok(value) if action == "reserve" && value == json!({"id":id}) => {
            Json(value).into_response()
        }
        Ok(value) if action == "reserve" && value == json!({"code":"unexecuted"}) => {
            (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
        }
        Ok(_) => return failure(None),
        Err(e) => return failure(e.as_database_error().and_then(|e| e.code()).as_deref()),
    };
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn claim_is_not_a_reservation_or_a_visibility_change() {
        let mut input = json!({"id":"01234567-89ab-4cde-8f01-234567890abc","contentType":"image/gif","sizeBytes":1,"etag":null});
        let claim = |v: &Value| command("/api/uploads/complete", v.to_string().as_bytes());
        assert_eq!(claim(&input).unwrap().1, "claim");
        assert!(command("/api/uploads/presign", input.to_string().as_bytes()).is_none());
        input["isPublic"] = json!(true);
        assert!(claim(&input).is_none());
        input.as_object_mut().unwrap().remove("isPublic");
        let id = "01234567-89AB-4CDE-8F01-234567890ABC";
        let app = |id: &str, v: &Value| {
            claims_path(
                &format!("/api/v1/fitness/photo-uploads/{id}/complete"),
                v.to_string().as_bytes(),
            )
        };
        assert!(app(id, &input));
        assert!(!app(&id.replace('0', "1"), &input));
        assert!(!app("bad", &input));
        input["sizeBytes"] = json!(10485761);
        assert!(claim(&input).is_none());
        assert!(!app(id, &input));
    }
}
