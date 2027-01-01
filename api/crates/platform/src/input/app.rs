//! What a request of the app sends. Its receipt covers the original bytes.
use super::{invalid, storable};
use crate::{
    contract::Contract,
    lane::{self, Missed, Turn},
    request::AppSession,
};
use axum::{
    body::to_bytes,
    extract::{FromRequest, Request},
    http::{StatusCode, header},
    response::Response,
};
use kamille_shared::ids::parse_uuid;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Clone)]
pub struct AppInput<const KEY: bool, const BODY: bool> {
    pub fields: Map<String, Value>,
    pub receipt: Option<(Uuid, String)>,
    pub query: String,
    pub method: axum::http::Method,
    _turn: Option<Turn>,
}

impl<S: Send + Sync, const KEY: bool, const BODY: bool> FromRequest<S> for AppInput<KEY, BODY> {
    type Rejection = Response;
    async fn from_request(req: Request, _: &S) -> Result<Self, Response> {
        let (parts, body) = req.into_parts();
        if parts.extensions.get::<AppSession>().is_none() {
            return Err(Contract::App.error(StatusCode::UNAUTHORIZED));
        }
        let single = |name: &str| {
            let mut vals = parts.headers.get_all(name).iter();
            let first = vals.next()?.to_str().ok()?;
            vals.next().is_none().then_some(first)
        };
        let key = if KEY {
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
        let bytes = to_bytes(body, 1_048_576)
            .await
            .map_err(|_| Contract::App.error(StatusCode::PAYLOAD_TOO_LARGE))?;
        let bad = || invalid(true, "", "The body is not valid JSON");
        let text = std::str::from_utf8(&bytes).map_err(|_| bad())?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        if text.encode_utf16().count() > 256_000 {
            return Err(invalid(
                true,
                "",
                "The body must be at most 256000 characters",
            ));
        }
        let fields = if BODY {
            if !single(header::CONTENT_TYPE.as_str()).is_some_and(|s| {
                s.split(';')
                    .next()
                    .is_some_and(|x| x.trim().eq_ignore_ascii_case("application/json"))
            }) {
                return Err(invalid(
                    true,
                    "Content-Type",
                    "Content-Type must be application/json",
                ));
            }
            let value = serde_json::from_str(text).map_err(|_| bad())?;
            if !storable(&value) {
                return Err(invalid(
                    true,
                    "",
                    "The body has a character that is not allowed",
                ));
            }
            let Value::Object(fields) = value else {
                return Err(invalid(true, "", "Expected an object"));
            };
            fields
        } else {
            Map::new()
        };
        let query = parts.uri.query().unwrap_or_default().to_owned();
        let target = if query.is_empty() {
            parts.uri.path().to_owned()
        } else {
            format!("{}?{query}", parts.uri.path())
        };
        let receipt = key.map(|id| {
            (
                id,
                hex::encode(Sha256::digest(format!("{} {target}\n{text}", parts.method))),
            )
        });
        let _turn = match key {
            Some(key) => lane::key(parts.extensions.get(), key)
                .await
                .map_err(Missed::app)?,
            None => None,
        };
        Ok(Self {
            fields,
            receipt,
            query,
            method: parts.method,
            _turn,
        })
    }
}
