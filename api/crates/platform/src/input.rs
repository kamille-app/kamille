//! Parse client JSON exactly once. Mobile retries identify the original
//! method, path including query and body before mapping any public fields.
mod app;
mod period;
mod zones;
pub use app::AppInput;
pub use period::{stats_range, stats_year};
pub use zones::{account_day, app_zone, day_for, mobile_day};

use crate::{
    contract::Contract,
    lane::{self, Missed, Turn},
};
use axum::{
    Json,
    body::to_bytes,
    extract::{FromRequest, Request},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use kamille_shared::ids::parse_uuid;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub struct Input<const APP: bool> {
    pub fields: Map<String, Value>,
    pub receipt: Option<(Uuid, String)>,
    pub turn: Option<Turn>,
}

pub fn invalid(app: bool, path: &str, message: &str) -> Response {
    if app {
        let error = json!({
            "code": "invalid_request",
            "message": "The request is not valid.",
            "issues": [{"path": path, "message": message}]
        });
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error": error})),
        )
            .into_response()
    } else {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"Invalid request data","details":message})),
        )
            .into_response()
    }
}

pub fn storable(v: &Value) -> bool {
    match v {
        Value::String(s) => !s.contains('\0'),
        Value::Array(items) => items.iter().all(storable),
        Value::Object(fields) => fields.iter().all(|(k, v)| !k.contains('\0') && storable(v)),
        _ => true,
    }
}

impl<S: Send + Sync, const APP: bool> FromRequest<S> for Input<APP> {
    type Rejection = Response;
    async fn from_request(req: Request, _: &S) -> Result<Self, Response> {
        let (parts, body) = req.into_parts();
        let contract = if APP { Contract::App } else { Contract::Web };
        let single = |name: &str| {
            let mut values = parts.headers.get_all(name).iter();
            let v = values.next()?.to_str().ok()?;
            values.next().is_none().then_some(v)
        };
        let key = if APP {
            Some(
                single("idempotency-key")
                    .and_then(parse_uuid)
                    .ok_or_else(|| {
                        invalid(
                            true,
                            "Idempotency-Key",
                            "Send an Idempotency-Key header with a UUID",
                        )
                    })?,
            )
        } else {
            None
        };
        if !single(header::CONTENT_TYPE.as_str()).is_some_and(|v| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")
        }) {
            return Err(if APP {
                invalid(
                    true,
                    "Content-Type",
                    "Content-Type must be application/json",
                )
            } else {
                contract.error(StatusCode::UNSUPPORTED_MEDIA_TYPE)
            });
        }
        let raw = to_bytes(body, 1_048_576)
            .await
            .map_err(|_| contract.error(StatusCode::PAYLOAD_TOO_LARGE))?;
        let bad = || {
            if APP {
                invalid(true, "", "The body is not valid JSON")
            } else {
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error":"Invalid JSON body"})),
                )
                    .into_response()
            }
        };
        let text = std::str::from_utf8(&raw).map_err(|_| bad())?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        if APP && text.encode_utf16().count() > 256_000 {
            return Err(invalid(
                true,
                "",
                "The body must be at most 256000 characters",
            ));
        }
        let value: Value = serde_json::from_str(text).map_err(|_| bad())?;
        if !storable(&value) {
            return Err(invalid(
                APP,
                "",
                "The body has a character that is not allowed",
            ));
        }
        let Value::Object(fields) = value else {
            return Err(invalid(APP, "", "Expected an object"));
        };
        let receipt = key.map(|key| {
            let target = parts.uri.path_and_query().map_or("/", |p| p.as_str());
            let target = if parts.uri.query() == Some("") {
                parts.uri.path()
            } else {
                target
            };
            let mut digest = Sha256::new();
            digest.update(format!("{} {target}\n", parts.method));
            digest.update(text);
            (key, hex::encode(digest.finalize()))
        });
        let turn = match key {
            Some(key) => lane::key(parts.extensions.get(), key)
                .await
                .map_err(Missed::app)?,
            None => None,
        };
        Ok(Self {
            fields,
            receipt,
            turn,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    #[tokio::test]
    async fn receipt_matches_the_gateway_before_normalizing_the_payload() {
        let req = Request::builder()
            .method("PATCH")
            .uri("/api/v1/settings/notifications?x=1&x=2")
            .header("idempotency-key", "438c220f-9f3c-419a-a530-ccccac55c42d")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{ "note": "café" }"#))
            .unwrap();
        let input = Input::<true>::from_request(req, &()).await.unwrap();
        // Fixture generated with requestHash in src/lib/api-v1/write.ts.
        assert_eq!(
            input.receipt.unwrap().1,
            "90b68b06be2faaa9129ff78779d5cc80b8582537c49709039e01916619d9f7ba"
        );
    }
}
