//! The mobile sign-in selects a single iPhone, even with multiple devices.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User, database::PREPARE};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/push/device", get(device))
}

/// Supplied only by the signed service assertion. The gateway keeps the
/// session identifier, APNs credentials and mobile bearer to itself.
#[derive(Clone)]
pub(crate) struct DeviceContext {
    pub(crate) key: String,
    pub(crate) available: bool,
}

#[derive(FromRow)]
struct Registration {
    enabled: bool,
    environment: String,
    registered_at: DateTime<Utc>,
}

fn summary(available: bool, registration: Option<Registration>) -> Value {
    let device = registration.as_ref();
    json!({
        "isAvailable": available,
        "isRegistered": device.is_some(),
        "isEnabled": device.map(|d| d.enabled),
        "environment": device.map(|d| &d.environment),
        "registeredAt": device.map(|d| d.registered_at.to_rfc3339_opts(SecondsFormat::Millis, true)),
    })
}

async fn device(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    context: Option<Extension<DeviceContext>>,
) -> Result<Response, ApiError> {
    // A gateway without device claims must finish locally. Never select a
    // different sign-in or treat a missing assertion as an unregistered phone.
    let Some(Extension(context)) = context else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    if context.key.len() != 64
        || !context
            .key
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let registration = sqlx::query_as::<_, Registration>(
        "SELECT enabled, environment, registered_at
           FROM public.kamille_api_push_devices
          WHERE user_id = $1 AND device_key = $2",
    )
    .bind(user.id)
    .bind(context.key)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(Json(summary(context.available, registration)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_is_independent_of_registration_and_device_switch() {
        assert_eq!(
            summary(true, None),
            json!({
                "isAvailable": true, "isRegistered": false,
                "isEnabled": null, "environment": null, "registeredAt": null
            })
        );
        let disabled = Registration {
            enabled: false,
            environment: "development".into(),
            registered_at: "2026-12-21T01:02:03.456789Z".parse().unwrap(),
        };
        assert_eq!(
            summary(false, Some(disabled)),
            json!({
                "isAvailable": false, "isRegistered": true,
                "isEnabled": false, "environment": "development",
                "registeredAt": "2026-12-21T01:02:03.456Z"
            })
        );
    }
}
