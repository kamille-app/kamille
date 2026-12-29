//! Signed, owner-only visibility updates. Storage addressing remains private.
use crate::{database::PREPARE, parse_uuid, training_week::web_date, write_auth::VerifiedWrite};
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
        .route("/api/files/toggle-visibility", post(set))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Move {
    day: String,
    bucket: String,
    region: String,
    http_base: String,
    cdn_base: Option<String>,
    slug: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Command {
    file_id: String,
    is_public: bool,
    snapshot: Option<String>,
    #[serde(rename = "move")]
    reservation: Option<Move>,
}

pub(crate) fn command(bytes: &[u8]) -> Option<Command> {
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let cmd: Command = serde_json::from_slice(bytes).ok()?;
    if cmd.file_id != parse_uuid(&cmd.file_id)?.to_string()
        || cmd
            .snapshot
            .as_ref()
            .is_some_and(|s| s.parse::<u32>().is_err() || !s.bytes().all(|v| v.is_ascii_digit()))
    {
        return None;
    }
    if let Some(m) = &cmd.reservation
        && (cmd.is_public
            || cmd.snapshot.is_none()
            || m.day.contains('-')
            || web_date(&m.day.replace('/', "-")).is_err()
            || m.slug.len() > 255
            || !m
                .slug
                .bytes()
                .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || v == b'-'))
    {
        return None;
    }
    Some(cmd)
}

fn receipt(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    if cmd.is_public && cmd.snapshot.is_some() && value == json!({"code":"not_verified"}) {
        return Some((StatusCode::BAD_REQUEST, Json(value)).into_response());
    }
    let at = value["updatedAt"].as_u64()?;
    if cmd.snapshot.is_none()
        || at > 8_640_000_000_000_000
        || value
            != json!({"id":cmd.file_id,"isPublic":cmd.is_public,"hidden":cmd.reservation.is_some(),"updatedAt":at})
    {
        return None;
    }
    Some(Json(value).into_response())
}

fn failure(state: Option<&str>) -> Response {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
    };
    (status, Json(json!({"code":code}))).into_response()
}

async fn set(
    State(pool): State<PgPool>,
    Extension(user): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_file_visibility($1,$2,$3::text::uuid,$4,$5)",
    )
    .bind(user.user_id)
    .bind(user.operation_id)
    .bind(&cmd.file_id)
    .bind(cmd.is_public)
    .bind(json!({"snapshot":cmd.snapshot,"move":cmd.reservation}))
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let response = match result {
        Ok(value) => receipt(&cmd, value),
        Err(error) => {
            let state = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            if state.as_deref() == Some("K0007") {
                return (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")])
                    .into_response();
            }
            return failure(state.as_deref());
        }
    };
    let Some(reply) = response else {
        let _ = tx.rollback().await;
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
    #[test]
    fn binds_snapshot_and_does_not_expose_the_registry() {
        let id = "11111111-1111-4111-8111-111111111111";
        let mut input = json!({"fileId":id,"isPublic":true,"snapshot":"8","move":null});
        let parse = |value: &Value| command(value.to_string().as_bytes());
        let cmd = parse(&input).unwrap();
        let mut value = json!({"id":id,"isPublic":true,"hidden":false,"updatedAt":100});
        assert!(receipt(&cmd, value.clone()).is_some());
        value["key"] = json!("private");
        assert!(receipt(&cmd, value).is_none());
        input["snapshot"] = json!("-1");
        assert!(parse(&input).is_none());
        input["snapshot"] = json!("8");
        input["userId"] = json!("other");
        assert!(parse(&input).is_none());
    }
}
