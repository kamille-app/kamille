//! Read-only information for the confirmation dialog. POST has a separate
//! signed preflight and always requires fresh proof in the gateway.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User, database::PREPARE};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/account/delete", get(status::<false>))
        .route("/api/v1/settings/account-deletion", get(status::<true>))
}

/// Only from the verified service assertion's `deletion` claim on these
/// two GETs. Bun computes the deadline from the original session.createdAt.
/// Never put an email fallback, token or session ID in the assertion.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeletionContext {
    username: Option<String>,
    is_admin: bool,
    recent_sign_in_until_ms: i64,
}

#[derive(FromRow)]
pub(crate) struct Status {
    has_password: Option<bool>,
    providers: Vec<String>,
    last_admin: bool,
}

impl Status {
    pub(crate) fn body<const MOBILE: bool>(
        self,
        username: &str,
        is_admin: bool,
        until: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Option<Value> {
        let proof = if self.has_password? {
            "password"
        } else {
            "recent_sign_in"
        };
        let last_admin = is_admin && self.last_admin;
        let recent = until > now;
        let deadline = until.to_rfc3339_opts(SecondsFormat::Millis, true);
        if MOBILE {
            return Some(json!({
                "confirmText": username,
                "proof": proof,
                "isRecentSignIn": recent,
                "recentSignInUntil": deadline,
                "isLastAdmin": last_admin,
            }));
        }
        // The web contract preserves the unsorted Better Auth query order.
        // Distinct providers can arrive in either order. Let Bun choose it.
        if self.providers.windows(2).any(|pair| pair[0] != pair[1]) {
            return None;
        }
        Some(json!({
            "username": username,
            "confirmText": username,
            "proof": proof,
            "recentSignIn": recent,
            "recentSignInUntil": deadline,
            "providers": self.providers,
            "lastAdmin": last_admin,
        }))
    }
}

async fn status<const MOBILE: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    context: Option<Extension<DeletionContext>>,
) -> Result<Response, ApiError> {
    let defer = || StatusCode::NO_CONTENT.into_response();
    let Some(Extension(context)) = context else {
        return Ok(defer());
    };
    // The fallback for a missing/empty username is the person's email.
    // Only the authenticated Bun handler has it.
    let Some(username) = context.username.filter(|name| !name.is_empty()) else {
        return Ok(defer());
    };
    let Some(until) = DateTime::from_timestamp_millis(context.recent_sign_in_until_ms) else {
        return Ok(defer());
    };
    let now = Utc::now();
    let row = sqlx::query_as::<_, Status>(
        "SELECT has_password, providers, last_admin
           FROM public.kamille_api_deletion_status
          WHERE user_id = $1",
    )
    .bind(user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|error| {
        if MOBILE {
            ApiError::mobile(error)
        } else {
            ApiError::database(error, "Could not load account information.")
        }
    })?;
    Ok(row
        .and_then(|row| row.body::<MOBILE>(&username, context.is_admin, until, now))
        .map_or_else(defer, |value| Json(value).into_response()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_and_mobile_have_separate_fields_and_expire_at_the_deadline() {
        let until = "2026-12-20T09:15:00.123Z".parse().unwrap();
        let row = || Status {
            has_password: Some(true),
            providers: vec!["google".into()],
            last_admin: true,
        };
        assert_eq!(
            row().body::<false>("Sam", true, until, until),
            Some(json!({
                "username": "Sam", "confirmText": "Sam", "proof": "password",
                "recentSignIn": false, "recentSignInUntil": "2026-12-20T09:15:00.123Z",
                "providers": ["google"], "lastAdmin": true
            }))
        );
        let before = until - chrono::Duration::milliseconds(1);
        assert_eq!(
            row().body::<true>("Sam", false, until, before),
            Some(json!({
                "confirmText": "Sam", "proof": "password", "isRecentSignIn": true,
                "recentSignInUntil": "2026-12-20T09:15:00.123Z", "isLastAdmin": false
            }))
        );
    }

    #[test]
    fn ambiguous_password_defers_both_clients_but_provider_order_only_affects_web() {
        let now = Utc::now();
        let row = |has_password| Status {
            has_password,
            providers: vec!["apple".into(), "google".into()],
            last_admin: false,
        };
        assert!(row(None).body::<true>("sam", false, now, now).is_none());
        assert!(row(None).body::<false>("sam", false, now, now).is_none());
        assert!(
            row(Some(false))
                .body::<false>("sam", false, now, now)
                .is_none()
        );
        assert_eq!(
            row(Some(false))
                .body::<true>("sam", false, now, now)
                .unwrap()["proof"],
            "recent_sign_in"
        );
    }
}
