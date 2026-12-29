//! Reset an eligible Hevy export or verify a Strava refresh target.
//! No provider request, account identifier or credential crosses this API.
use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/workouts/{id}/hevy", post(write))
        .route("/api/fitness/workouts/{id}/refresh", post(write))
}

fn command<'a>(uri: &'a Uri, body: &[u8]) -> Option<(Uuid, &'a str)> {
    let (id, action) = uri
        .path()
        .strip_prefix("/api/fitness/workouts/")?
        .split_once('/')?;
    if !matches!(action, "hevy" | "refresh") || body != b"{}" {
        return None;
    }
    Some((parse_uuid(id)?, action))
}
fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({"code":code}))).into_response()
}
async fn write(
    State(pool): State<PgPool>,
    Extension(user): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some((id, action)) = command(&uri, &body) else {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_workout_integration($1,$2,$3,$4)",
    )
    .bind(user.user_id)
    .bind(user.operation_id)
    .bind(id)
    .bind(action)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    match result {
        Ok(value) if value == json!({"id":id}) => Json(value).into_response(),
        Ok(value) if value == json!({"code":"missing"}) => error(StatusCode::NOT_FOUND, "missing"),
        Ok(value) if action == "refresh" && value == json!({"code":"not_strava"}) => {
            error(StatusCode::BAD_REQUEST, "not_strava")
        }
        Err(e) if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("K0001") => {
            error(StatusCode::CONFLICT, "replay")
        }
        _ => error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_signed_web_path_selects_the_workout_and_action() {
        let id = "604711c2-d11d-45d7-8612-3bac8fdfe16f";
        for action in ["hevy", "refresh"] {
            let uri = format!("/api/fitness/workouts/{id}/{action}?id=ignored")
                .parse()
                .unwrap();
            assert_eq!(
                command(&uri, b"{}"),
                Some((parse_uuid(id).unwrap(), action))
            );
            assert!(command(&uri, br#"{"userId":"other"}"#).is_none());
        }
        for path in [
            format!("/api/v1/fitness/workouts/{id}/refresh"),
            format!("/api/fitness/workouts/{id}/retry"),
            "/api/fitness/workouts/bad/hevy".to_owned(),
        ] {
            assert!(command(&path.parse().unwrap(), b"{}").is_none());
        }
    }
}
