//! Signed account operations with no provider material. The signed viewer and
//! matched path are the only inputs to each account decision.
use crate::{database::PREPARE, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/github/setup", post(write))
        .route("/api/integrations/hevy/connect", post(write))
        .route("/api/v1/fitness/connections/{service}", put(write))
}

fn provider(uri: &Uri, body: &[u8]) -> Option<&'static str> {
    if uri.query().is_some() || body != b"{}" {
        return None;
    }
    match uri.path() {
        "/api/integrations/github/setup" => Some("github"),
        "/api/integrations/hevy/connect" | "/api/v1/fitness/connections/hevy" => Some("hevy"),
        _ => None,
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Hevy {
    account_id: Uuid,
    state_id: Uuid,
    existing_account: bool,
    existing_state: bool,
}
fn checked(provider: &str, data: Value) -> Option<Value> {
    match provider {
        "hevy" => {
            let plan: Hevy = serde_json::from_value(data).ok()?;
            if !plan.existing_account && plan.existing_state {
                return None;
            }
            serde_json::to_value(plan).ok()
        }
        "github"
            if data.as_object()?.len() == 1
                && matches!(
                    data["result"].as_str()?,
                    "requested" | "cooldown" | "not_connected"
                ) =>
        {
            Some(data)
        }
        _ => None,
    }
}
async fn write(
    State(pool): State<PgPool>,
    Extension(user): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(provider) = provider(&uri, &body) else {
        return (StatusCode::BAD_REQUEST, Json(json!({"code":"bad_request"}))).into_response();
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_provider_connection($1,$2,$3)")
            .bind(user.user_id)
            .bind(user.operation_id)
            .bind(provider)
            .persistent(*PREPARE)
            .fetch_one(&pool)
            .await;
    match result {
        Ok(value) => {
            if let Some(data) = checked(provider, value) {
                return Json(data).into_response();
            }
        }
        Err(e) if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("K0001") => {
            return (StatusCode::CONFLICT, Json(json!({"code":"replay"}))).into_response();
        }
        Err(_) => (),
    }
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"code":"internal_error"})),
    )
        .into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_keys_or_installation_can_select_an_account() {
        let setup = "/api/integrations/github/setup";
        assert_eq!(provider(&setup.parse().unwrap(), b"{}"), Some("github"));
        assert!(
            provider(
                &format!("{setup}?installation_id=123").parse().unwrap(),
                b"{}"
            )
            .is_none()
        );
        assert!(
            provider(
                &"/api/integrations/hevy/connect".parse().unwrap(),
                br#"{"apiKey":"secret"}"#
            )
            .is_none()
        );
        let app = |service: &str, body: &[u8]| {
            let uri = format!("/api/v1/fitness/connections/{service}");
            provider(&uri.parse().unwrap(), body)
        };
        assert_eq!(app("hevy", b"{}"), Some("hevy"));
        assert!(app("hevy", br#"{"apiKey":"secret"}"#).is_none());
        assert!(app("strava", b"{}").is_none());
        assert!(app("github", b"{}").is_none());
        assert!(checked("github", json!({"result":"requested","token":"secret"})).is_none());
        assert!(checked("hevy",json!({"accountId":Uuid::nil(),"stateId":Uuid::nil(),"existingAccount":false,"existingState":true})).is_none());
    }
}
