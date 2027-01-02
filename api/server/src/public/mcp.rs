//! Stateless MCP. Authenticate before reading even a chunked body. Only the
//! token digest and SDK inputs go on to the tools.
mod native;
use super::{Repeat, Writer};
use axum::{
    Extension, Json, Router,
    body::to_bytes,
    extract::Request,
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    hash::Hash,
    net::{IpAddr, Ipv6Addr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_BYTES: usize = 256 * 1024;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/mcp", get(handle).post(handle).delete(handle))
        .layer(Extension(Arc::new(Mutex::new(PreAuth::default()))))
}

fn digest(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let mut parts = values.next()?.to_str().ok()?.split_ascii_whitespace();
    if values.next().is_some() || !parts.next()?.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = parts.next()?;
    (parts.next().is_none()).then(|| hex::encode(Sha256::digest(token.as_bytes())))
}

fn network(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v) => Ipv6Addr::from(u128::from(v) & (u128::MAX << 64)).into(),
        v => v,
    }
}

// Bound each set separately. Never evict an active counter to admit a new
// key. At capacity new keys share one extra window until space opens up.
struct Windows<K> {
    keys: HashMap<K, (u8, Instant)>,
    overflow: Option<(u8, Instant)>,
    sweep: Option<Instant>,
}

impl<K> Default for Windows<K> {
    fn default() -> Self {
        Self {
            keys: HashMap::new(),
            overflow: None,
            sweep: None,
        }
    }
}

impl<K: Eq + Hash> Windows<K> {
    fn count(&mut self, key: K, now: Instant, limit: u8, hit: bool) -> Option<u64> {
        self.take(key, now, limit, u8::from(hit))
    }
    fn take(&mut self, key: K, now: Instant, limit: u8, cost: u8) -> Option<u64> {
        if self.sweep.is_none_or(|at| at <= now) {
            self.keys.retain(|_, (_, end)| *end > now);
            self.sweep = Some(now + Duration::from_secs(5));
        }
        let fresh = (0, now + Duration::from_secs(60));
        let window = if let Some(window) = self.keys.get_mut(&key) {
            window
        } else if self.keys.len() >= 10_000 {
            self.overflow.get_or_insert(fresh)
        } else if cost != 0 {
            self.keys.entry(key).or_insert(fresh)
        } else {
            return None;
        };
        if window.1 <= now {
            *window = fresh;
        }
        if window.0 >= limit || cost > limit - window.0 {
            return Some((window.1 - now).as_secs_f64().ceil() as u64);
        }
        window.0 += cost;
        None
    }
}

#[derive(Default)]
struct PreAuth {
    failures: Windows<IpAddr>,
    tokens: Windows<String>,
    accounts: Windows<String>,
}

impl PreAuth {
    fn before(&mut self, ip: IpAddr, hash: &str, now: Instant) -> Option<u64> {
        self.failures
            .count(network(ip), now, 60, false)
            .or_else(|| self.tokens.count(hash.to_owned(), now, 120, true))
    }

    fn invalid(&mut self, ip: IpAddr, hash: &str, now: Instant) {
        self.failures.count(network(ip), now, 60, true);
        self.tokens.keys.remove(hash);
    }
}

fn error(status: StatusCode, code: i32, message: &str) -> Response {
    (
        status,
        Json(json!({"jsonrpc":"2.0","id":null,"error":{"code":code,"message":message}})),
    )
        .into_response()
}

fn unauthorized(presented: bool) -> Response {
    let message = if presented {
        "Invalid bearer token"
    } else {
        "Missing bearer token"
    };
    let mut response = error(StatusCode::UNAUTHORIZED, -32001, message);
    let mut challenge = format!(
        r#"Bearer realm="kamille", resource_metadata="{}/.well-known/oauth-protected-resource/mcp", scope="read write""#,
        kamille_api::origin::api()
    );
    if presented {
        challenge.push_str(r#", error="invalid_token", error_description="Invalid bearer token""#);
    }
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, challenge.parse().unwrap());
    response.headers_mut().insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        "WWW-Authenticate".parse().unwrap(),
    );
    response
}

fn limited(seconds: u64) -> Response {
    let mut response = error(
        StatusCode::TOO_MANY_REQUESTS,
        -32000,
        &format!("Too many requests. Try again in {seconds} seconds."),
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, seconds.into());
    response
}

/// The database was busy before any tool ran.
fn busy() -> Response {
    let mut response = error(
        StatusCode::SERVICE_UNAVAILABLE,
        -32000,
        Repeat::Safe.message(),
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, kamille_platform::lane::WAIT.into());
    response
}

/// This server cannot look at a token. Nobody knows until when, so there is no `Retry-After`.
/// The answer has the ID of the message, if it is one request.
async fn unavailable(req: Request) -> Response {
    let bytes = to_bytes(req.into_body(), MAX_BYTES)
        .await
        .unwrap_or_default();
    let sent: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let id = sent.get("id").filter(|id| id.is_string() || id.is_number());
    let body = json!({"jsonrpc":"2.0","id":id,
        "error":{"code":-32000,"message":"Temporarily unavailable."}});
    (StatusCode::SERVICE_UNAVAILABLE, Json(body)).into_response()
}

pub(super) fn internal() -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, -32603, "Internal error")
}

async fn dispatch_data(req: Request, hash: &str) -> Result<Value, Response> {
    let (parts, body) = req.into_parts();
    let too_large = || {
        error(
            StatusCode::PAYLOAD_TOO_LARGE,
            -32000,
            &format!("Payload Too Large: Request body must not exceed {MAX_BYTES} bytes"),
        )
    };
    if parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|n| n.to_str().ok()?.parse::<u64>().ok())
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(too_large());
    }
    let bytes = to_bytes(body, MAX_BYTES).await.map_err(|_| too_large())?;
    let field = |name: &str| {
        let values: Vec<_> = parts
            .headers
            .get_all(name)
            .iter()
            .map(|v| v.to_str().unwrap_or_default())
            .collect();
        (!values.is_empty()).then(|| values.join(", "))
    };
    Ok(json!({
        "tokenHash":hash,
        "message":STANDARD.encode(bytes),
        "accept":field("accept"),
        "contentType":field("content-type"),
        "protocolVersion":field("mcp-protocol-version")
    }))
}

async fn handle(
    reader: Option<Extension<PgPool>>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(ip): Extension<IpAddr>,
    Extension(limits): Extension<Arc<Mutex<PreAuth>>>,
    req: Request,
) -> Response {
    let Some(hash) = digest(req.headers()) else {
        return unauthorized(false);
    };
    // A token is checked with the writer, because its use is noted. The tools run in this
    // process, next to the workers.
    let works = std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1");
    let Some(writer) = writer.filter(|_| works) else {
        return unavailable(req).await;
    };
    if let Some(wait) = limits.lock().unwrap().before(ip, &hash, Instant::now()) {
        return limited(wait);
    }
    let response = native::serve(reader.as_deref(), &writer, &limits, req, &hash)
        .await
        .unwrap_or_else(|r| r);
    if response.status() == StatusCode::UNAUTHORIZED {
        limits.lock().unwrap().invalid(ip, &hash, Instant::now());
        return unauthorized(true);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    #[tokio::test]
    async fn bearer_only_and_discovery_challenge_before_any_job() {
        for method in [Method::GET, Method::DELETE, Method::POST] {
            let req = Request::builder()
                .method(method)
                .header(header::COOKIE, "session=website")
                .body(Body::empty())
                .unwrap();
            let response = handle(
                None,
                Extension(Writer(None)),
                Extension("192.0.2.1".parse().unwrap()),
                Extension(Arc::default()),
                req,
            )
            .await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            let challenge = response.headers()[header::WWW_AUTHENTICATE]
                .to_str()
                .unwrap();
            assert!(challenge.contains(&format!(
                "{}/.well-known/oauth-protected-resource/mcp",
                kamille_api::origin::api()
            )));
            assert!(!challenge.contains("invalid_token"));
            assert_eq!(
                response.headers()[header::ACCESS_CONTROL_EXPOSE_HEADERS],
                "WWW-Authenticate"
            );
            let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap(),
                json!({"jsonrpc":"2.0","error":{"code":-32001,"message":"Missing bearer token"},"id":null})
            );
        }
        assert!(
            unauthorized(true).headers()[header::WWW_AUTHENTICATE]
                .to_str()
                .unwrap()
                .contains(r#"error="invalid_token""#)
        );
    }

    #[tokio::test]
    async fn a_server_that_cannot_look_at_a_token_says_so() {
        let call = |id: Value, tool: &str| {
            json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":tool}})
                .to_string()
        };
        let ask = |method: &str| json!({"jsonrpc":"2.0","id":7,"method":method}).to_string();
        for (sent, id) in [
            (call(json!(7), "whoami"), json!(7)),
            (call(json!("a"), "add_task"), json!("a")),
            (ask("initialize"), json!(7)),
            (ask("tools/list"), json!(7)),
            (ask("ping"), json!(7)),
            // Without the ID of one request: a notification, several messages, no message.
            (
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string(),
                Value::Null,
            ),
            (format!("[{}]", ask("ping")), Value::Null),
            (call(json!({"no":"id"}), "whoami"), Value::Null),
            ("{".into(), Value::Null),
            (String::new(), Value::Null),
        ] {
            let req = Request::builder()
                .method(Method::POST)
                .header(header::AUTHORIZATION, "Bearer example")
                .body(Body::from(sent.clone()))
                .unwrap();
            let limits = Arc::default();
            let response = handle(
                None,
                Extension(Writer(None)),
                Extension("192.0.2.1".parse().unwrap()),
                Extension(Arc::clone(&limits)),
                req,
            )
            .await;
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert!(!response.headers().contains_key(header::RETRY_AFTER));
            assert!(!response.headers().contains_key(header::WWW_AUTHENTICATE));
            assert!(limits.lock().unwrap().tokens.keys.is_empty());
            let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap(),
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"Temporarily unavailable."}}),
                "{sent}"
            );
        }
    }

    #[test]
    fn rejects_ambiguous_authorization() {
        let mut headers = HeaderMap::new();
        for value in ["Basic abc", "Bearer", "Bearer abc def"] {
            headers.insert(header::AUTHORIZATION, value.parse().unwrap());
            assert_eq!(digest(&headers), None);
        }
        headers.insert(header::AUTHORIZATION, "bearer  abc".parse().unwrap());
        assert_eq!(
            digest(&headers).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        headers.append(header::AUTHORIZATION, "Bearer def".parse().unwrap());
        assert_eq!(digest(&headers), None);
    }

    #[test]
    fn limits_failures_by_network_and_presentations_by_digest() {
        let now = Instant::now();
        let mut limits = PreAuth::default();
        let first = "2001:db8::1".parse().unwrap();
        let same = "2001:db8::2".parse().unwrap();
        let other = "2001:db8:0:1::1".parse().unwrap();
        for i in 0..60 {
            let guess = i.to_string();
            assert_eq!(limits.before(first, &guess, now), None);
            limits.invalid(first, &guess, now);
        }
        assert!(limits.tokens.keys.is_empty());
        assert_eq!(limits.before(same, "next", now), Some(60));
        for _ in 0..120 {
            assert_eq!(limits.before(other, "valid", now), None);
        }
        assert_eq!(
            limits.before("192.0.2.8".parse().unwrap(), "valid", now),
            Some(60)
        );
        assert_eq!(limits.before(other, "another", now), None);
        assert_eq!(
            limits.before(first, "valid", now + Duration::from_secs(60)),
            None
        );
        assert_eq!(limited(17).headers()[header::RETRY_AFTER], "17");
    }

    #[tokio::test]
    async fn sdk_message_is_bounded_and_excludes_credentials() {
        let request = |declared: usize, size: usize| {
            Request::builder()
                .header(header::CONTENT_LENGTH, declared)
                .header(header::AUTHORIZATION, "Bearer secret")
                .header(header::COOKIE, "session=private")
                .header(header::ACCEPT, "application/json")
                .header(header::ACCEPT, "text/event-stream")
                .header("mcp-protocol-version", "2025-03-26")
                .body(Body::from(vec![b'x'; size]))
                .unwrap()
        };
        for req in [request(MAX_BYTES + 1, 1), request(1, MAX_BYTES + 1)] {
            let response = dispatch_data(req, "hash").await.unwrap_err();
            assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        }
        let job = dispatch_data(request(MAX_BYTES, MAX_BYTES), "hash")
            .await
            .unwrap();
        assert_eq!(
            job,
            json!({
                "tokenHash":"hash", "message":STANDARD.encode(vec![b'x'; MAX_BYTES]),
                "accept":"application/json, text/event-stream",
                "protocolVersion":"2025-03-26","contentType":null
            })
        );
    }
}
