//! One-shot background operations. Neither a cookie nor an app bearer token
//! crosses this boundary. The worker verifies the session again before use.
use super::{
    AppSession, Contract,
    crypto::Key,
    input::{invalid, storable},
    lane::{self, Turn},
};
use axum::{
    body::to_bytes,
    extract::{FromRequest, Request},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct AppInput<const KEY: bool, const BODY: bool> {
    pub fields: Map<String, Value>,
    pub receipt: Option<(Uuid, String)>,
    pub query: String,
    pub method: axum::http::Method,
    target: String,
    raw: String,
    session: AppSession,
    _turn: Option<Turn>,
}

impl<S: Send + Sync, const KEY: bool, const BODY: bool> FromRequest<S> for AppInput<KEY, BODY> {
    type Rejection = Response;
    async fn from_request(req: Request, _: &S) -> Result<Self, Response> {
        let (parts, body) = req.into_parts();
        let session = parts
            .extensions
            .get::<AppSession>()
            .cloned()
            .ok_or_else(|| Contract::App.error(StatusCode::UNAUTHORIZED))?;
        let single = |name: &str| {
            let mut vals = parts.headers.get_all(name).iter();
            let first = vals.next()?.to_str().ok()?;
            vals.next().is_none().then_some(first)
        };
        let key = if KEY {
            Some(
                single("idempotency-key")
                    .and_then(crate::parse_uuid)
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
            Some(key) => lane::key(parts.extensions.get(), key).await?,
            None => None,
        };
        Ok(Self {
            fields,
            receipt,
            query,
            target,
            method: parts.method,
            raw: text.to_owned(),
            session,
            _turn,
        })
    }
}

pub(super) async fn app<const K: bool, const B: bool>(
    writer: &PgPool,
    user: &str,
    action: &str,
    params: Value,
    input: AppInput<K, B>,
) -> Response {
    let data = json!({"session":input.session.id,"signedInAt":input.session.signed_in_at,"params":params,
        "method":input.method.as_str(),"target":input.target,"raw":input.raw,"key":input.receipt.map(|r|r.0)});
    run(writer, user, action, data).await
}
pub(super) async fn run(writer: &PgPool, user: &str, action: &str, data: Value) -> Response {
    execute(writer, user, action, data)
        .await
        .unwrap_or_else(|| Contract::App.error(StatusCode::SERVICE_UNAVAILABLE))
}
async fn execute(writer: &PgPool, user: &str, action: &str, data: Value) -> Option<Response> {
    if kamille_api::jobs::schedules::standalone() {
        tracing::error!(action, "legacy request unavailable in standalone mode");
        return None;
    }
    let key = Key::load()?;
    let id = Uuid::new_v4();
    let issued = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    let (cipher, iv) = key.seal(
        &json!({"id":id,"user":user,"action":action,"data":data,"issued":issued}).to_string(),
    )?;
    if !sqlx::query_scalar::<_, bool>("SELECT public.kamille_api_operation($1,$2)")
        .bind(id)
        .bind(json!([cipher, iv]))
        .persistent(*crate::database::PREPARE)
        .fetch_one(writer)
        .await
        .ok()?
    {
        return None;
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(40);
    let mut delay = 25;
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(delay)).await;
        delay = (delay * 2).min(400);
        let answer = sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_api_operation_result($1)",
        )
        .bind(id)
        .persistent(*crate::database::PREPARE)
        .fetch_one(writer)
        .await
        .ok()?;
        let Some(answer) = answer else { continue };
        let decoded = key.open(answer[0].as_str()?, answer[1].as_str()?)?;
        let value: Value = serde_json::from_str(&decoded).ok()?;
        if value["reply"] != id.to_string() {
            return None;
        }
        let status = StatusCode::from_u16(value["status"].as_u64()?.try_into().ok()?).ok()?;
        let mut out = (status, value["body"].as_str()?.to_owned()).into_response();
        out.headers_mut().remove(header::CONTENT_TYPE);
        for name in [
            "content-type",
            "retry-after",
            "idempotency-replayed",
            "allow",
            "www-authenticate",
            "access-control-expose-headers",
            "mcp-protocol-version",
            "etag",
            "last-modified",
            "location",
        ] {
            if let Some(v) = value["headers"][name].as_str() {
                out.headers_mut().insert(name, v.parse().ok()?);
            }
        }
        return Some(out);
    }
    None
}
