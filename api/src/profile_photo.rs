//! The writer binds Bun's original file snapshot without returning any keys.
use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/profile/set-picture", post(save))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Picture {
    file_id: String,
    snapshot: Option<String>,
    visibility: String,
    keep_current: bool,
}
pub(crate) fn command(body: &[u8]) -> Option<Picture> {
    let input: Picture = serde_json::from_slice(body).ok()?;
    if serde_json::to_value(&input).ok()? != serde_json::from_slice::<Value>(body).ok()?
        || parse_uuid(&input.file_id)?.to_string() != input.file_id
        || !matches!(input.visibility.as_str(), "public" | "private")
        || input
            .snapshot
            .as_ref()
            .is_some_and(|s| s.parse::<u32>().map_or(true, |v| v.to_string() != *s))
    {
        return None;
    }
    Some(input)
}
fn receipt(input: &Picture, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    input.snapshot.as_ref()?;
    if value == json!({"code":"not_image"}) || value == json!({"code":"not_verified"}) {
        return Some((StatusCode::BAD_REQUEST, Json(value)).into_response());
    }
    let id = parse_uuid(value["id"].as_str()?)?;
    let visibility = value["visibility"].as_str()?;
    let created = value["createdAt"].as_u64()?;
    let updated = value["updatedAt"].as_u64()?;
    if !matches!(visibility, "public" | "private")
        || (!input.keep_current && visibility != input.visibility)
        || created > 8_640_000_000_000_000
        || updated > 8_640_000_000_000_000
        || value
            != json!({"id":id,"fileId":input.file_id,"visibility":visibility,"createdAt":created,"updatedAt":updated})
    {
        return None;
    }
    Some(Json(value).into_response())
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
    };
    (status, Json(json!({"code":reason}))).into_response()
}

async fn save(
    State(pool): State<PgPool>,
    Extension(user): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some(input) = command(&body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result=sqlx::query_scalar::<_,Value>("SELECT public.kamille_api_profile_photo($1,$2,$3::text::uuid,$4)")
        .bind(user.user_id).bind(user.operation_id).bind(&input.file_id)
        .bind(json!({"snapshot":input.snapshot,"visibility":input.visibility,"keepCurrent":input.keep_current}))
        .persistent(*PREPARE).fetch_one(&mut *tx).await;
    let reply = match result {
        Ok(value) => receipt(&input, value),
        Err(error) => {
            let state = error.as_database_error().and_then(|e| e.code());
            return failure(state.as_deref());
        }
    };
    let Some(reply) = reply else {
        return failure(None);
    };
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "ae2166cd-2ed3-44d7-bbe6-a5bf4f238bf7";
    fn input() -> Value {
        json!({"fileId":ID,"snapshot":"321","visibility":"private","keepCurrent":false})
    }
    #[test]
    fn validates_scoped_snapshot_and_refuses_duplicate_keys() {
        for (key, value) in [
            ("fileId", json!("bad")),
            ("visibility", json!("hidden")),
            ("snapshot", json!("-1")),
            ("keepCurrent", json!("false")),
            ("userId", json!("other")),
            ("key", json!("private")),
        ] {
            let mut data = input();
            data[key] = value;
            assert!(command(data.to_string().as_bytes()).is_none());
        }
        let duplicate = input()
            .to_string()
            .replacen('{', r#"{"keepCurrent":true,"#, 1);
        assert!(command(duplicate.as_bytes()).is_none());
    }
    #[test]
    fn current_visibility_requires_explicit_opt_in() {
        let mut cmd = command(input().to_string().as_bytes()).unwrap();
        let mut result =
            json!({"id":ID,"fileId":ID,"visibility":"public","createdAt":123,"updatedAt":234});
        assert!(receipt(&cmd, result.clone()).is_none());
        cmd.keep_current = true;
        assert!(receipt(&cmd, result.clone()).is_some());
        result["key"] = json!("private");
        assert!(receipt(&cmd, result).is_none());
    }
}
