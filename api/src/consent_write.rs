//! A browser decision after the gateway checked the request, PKCE and
//! recent sign-in. Only the authorization code digest may cross this boundary.
use crate::{consent_read::digest, database::PREPARE, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/oauth/consent", post(approve))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Approval {
    client_id: String,
    redirect_digest: String,
    code_hash: String,
    challenge: String,
    requested: String,
    granted: String,
    recent_until: i64,
}

impl Approval {
    fn scopes(&self) -> Option<&'static str> {
        match (self.requested.as_str(), self.granted.as_str()) {
            ("read write", "read write") => Some("read write"),
            ("read", "read" | "read write") | ("read write", "read") => Some("read"),
            _ => None,
        }
    }
    fn valid(&self) -> bool {
        digest(&self.redirect_digest)
            && digest(&self.code_hash)
            && (1..=200).contains(&self.client_id.encode_utf16().count())
            && !self.client_id.contains('\0')
            && self.challenge.len() == 43
            && self
                .challenge
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    }
}

async fn approve(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    Json(input): Json<Approval>,
) -> Response {
    let Some(scopes) = input.scopes().filter(|_| input.valid()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if input.recent_until <= Utc::now().timestamp_millis() {
        return (
            StatusCode::CONFLICT,
            Json(json!({"code":"reauth_required"})),
        )
            .into_response();
    }
    let data = json!({
        "clientId":input.client_id,"redirectDigest":input.redirect_digest,
        "codeHash":input.code_hash,"challenge":input.challenge,"scopes":scopes
    });
    let failed = || StatusCode::INTERNAL_SERVER_ERROR.into_response();
    let Ok(mut tx) = pool.begin().await else {
        return failed();
    };
    let result = sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_consent($1,$2,$3)")
        .bind(v.user_id)
        .bind(v.operation_id)
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await;
    let status = match result {
        Ok(ref value) if value == &json!({"scopes":scopes}) => StatusCode::OK,
        Ok(ref value) if value == &json!({"code":"registration_changed"}) => StatusCode::CONFLICT,
        Err(ref e) if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("K0001") => {
            return (StatusCode::CONFLICT, Json(json!({"code":"replay"}))).into_response();
        }
        _ => return failed(),
    };
    if tx.commit().await.is_err() {
        return failed();
    }
    (status, Json(result.unwrap())).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approved_scopes_cannot_outgrow_requested_scopes() {
        let mut data = json!({"clientId":"client","redirectDigest":"a".repeat(64),"codeHash":"b".repeat(64),"challenge":"x".repeat(43),"recentUntil":0,"requested":"read","granted":"read write"});
        let mut request: Approval = serde_json::from_value(data.clone()).unwrap();
        assert!(request.valid());
        assert_eq!(request.scopes(), Some("read"));
        request.requested = "read write".into();
        assert_eq!(request.scopes(), Some("read write"));
        request.granted = "write".into();
        assert_eq!(request.scopes(), None);
        request.challenge.clear();
        assert!(!request.valid());
        data["code"] = json!("raw");
        assert!(serde_json::from_value::<Approval>(data).is_err());
    }
}
