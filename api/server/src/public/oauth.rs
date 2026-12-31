//! Public MCP OAuth endpoints. Never read a browser session here. The only
//! redirect is to our own consent page, which validates the request again.
use super::{Bucket, Limits, Writer, consent};
use axum::{
    Extension, Json, Router,
    body::to_bytes,
    extract::Request,
    http::{HeaderValue, StatusCode, Uri, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use url::form_urlencoded;

mod store;
const BODY_LIMIT: usize = 1_048_576;
const CORS: [(axum::http::HeaderName, &str); 4] = [
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST, OPTIONS"),
    (
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        "Authorization, Content-Type, MCP-Protocol-Version",
    ),
    (header::ACCESS_CONTROL_MAX_AGE, "86400"),
];

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/.well-known/{*path}", get(discovery).options(preflight))
        .route("/oauth/authorize", get(authorize))
        .route("/oauth/register", post(register).options(preflight))
        .route(
            "/oauth/token",
            post(credentials::<false>).options(preflight),
        )
        .route(
            "/oauth/revoke",
            post(credentials::<true>).options(preflight),
        )
        .layer(Extension(Arc::new(OAuthLimits::default())))
}

async fn preflight() -> Response {
    (StatusCode::NO_CONTENT, CORS).into_response()
}

async fn discovery(uri: Uri) -> Response {
    let issuer = kamille_api::origin::api();
    let methods = ["client_secret_basic", "client_secret_post", "none"];
    let body = match uri.path().trim_end_matches('/') {
        "/.well-known/oauth-protected-resource" | "/.well-known/oauth-protected-resource/mcp" => {
            json!({
                "resource": format!("{issuer}/mcp"),
                "authorization_servers": [issuer],
                "scopes_supported": ["read", "write"],
                "bearer_methods_supported": ["header"],
                "resource_name": "Kamille",
            })
        }
        "/.well-known/oauth-authorization-server" | "/.well-known/openid-configuration" => json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{issuer}/oauth/authorize"),
            "token_endpoint": format!("{issuer}/oauth/token"),
            "registration_endpoint": format!("{issuer}/oauth/register"),
            "revocation_endpoint": format!("{issuer}/oauth/revoke"),
            "scopes_supported": ["read", "write"],
            "response_types_supported": ["code"],
            "response_modes_supported": ["query"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": methods,
            "revocation_endpoint_auth_methods_supported": methods,
            "authorization_response_iss_parameter_supported": true,
        }),
        _ => return (StatusCode::NOT_FOUND, "Not found").into_response(),
    };
    (
        CORS,
        [(header::CACHE_CONTROL, "public, max-age=3600")],
        Json(body),
    )
        .into_response()
}

fn oauth_response(response: Response) -> Response {
    (
        CORS,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::PRAGMA, "no-cache"),
        ],
        response,
    )
        .into_response()
}

fn error(status: StatusCode, code: &str, description: &str) -> Response {
    oauth_response(
        (
            status,
            Json(json!({"error":code,"error_description":description})),
        )
            .into_response(),
    )
}

fn limited(seconds: u64, message: &str) -> Response {
    let mut response = error(
        StatusCode::TOO_MANY_REQUESTS,
        "temporarily_unavailable",
        message,
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, seconds.into());
    response
}

fn error_page(status: StatusCode, message: &str) -> Response {
    let message = message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;");
    let page = format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Can't connect to Kamille</title></head><body style="font-family: system-ui, sans-serif; max-width: 32rem; margin: 4rem auto; padding: 0 1rem"><h1 style="font-size: 1.25rem">Can't connect to Kamille</h1><p>{message}</p><p>Remove the connector in the app you came from and add it again.</p></body></html>"#
    );
    (status, [(header::CACHE_CONTROL, "no-store")], Html(page)).into_response()
}

pub(super) const AUTHORIZE_FIELDS: [&str; 8] = [
    "response_type",
    "client_id",
    "redirect_uri",
    "scope",
    "state",
    "code_challenge",
    "code_challenge_method",
    "resource",
];

fn authorize_params(uri: &Uri) -> Result<Map<String, Value>, &'static str> {
    let query = uri.query().unwrap_or("").as_bytes();
    let mut params = consent::single(form_urlencoded::parse(query).into_owned())?;
    params.retain(|k, v| {
        AUTHORIZE_FIELDS.contains(&k.as_str())
            && v.as_str().is_some_and(|s| s.encode_utf16().count() <= 2000)
    });
    Ok(params)
}

async fn authorize(
    Extension(writer): Extension<Writer>,
    Extension(ip): Extension<IpAddr>,
    Extension(limits): Extension<Arc<Limits>>,
    uri: Uri,
) -> Response {
    if limits.hit(Bucket::SignedOut(ip)).is_some() {
        return error_page(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many sign-in attempts from here. Wait a minute, then try again.",
        );
    }
    let params = match authorize_params(&uri) {
        Ok(params) => params,
        Err(message) => return error_page(StatusCode::BAD_REQUEST, message),
    };
    if params
        .get("client_id")
        .and_then(Value::as_str)
        .is_none_or(|id| id.is_empty() || id.contains('\0') || id.encode_utf16().count() > 200)
    {
        return error_page(
            StatusCode::BAD_REQUEST,
            "This app isn't registered with Kamille.",
        );
    }
    let unavailable = || error_page(StatusCode::SERVICE_UNAVAILABLE, "Sign-in unavailable.");
    let Some(pool) = writer.0 else {
        return unavailable();
    };
    match consent::check(&pool, params.clone()).await {
        Ok(()) => consent_redirect(&params),
        Err(crate::ApiError::Web(StatusCode::BAD_REQUEST, message)) => {
            error_page(StatusCode::BAD_REQUEST, message)
        }
        Err(_) => unavailable(),
    }
}

fn consent_redirect(params: &Map<String, Value>) -> Response {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for key in AUTHORIZE_FIELDS {
        if let Some(value) = params.get(key).and_then(Value::as_str) {
            query.append_pair(key, value);
        }
    }
    let location = format!("/oauth/consent?{}", query.finish());
    (
        StatusCode::FOUND,
        [
            (header::LOCATION, location.as_str()),
            (header::CACHE_CONTROL, "no-store"),
        ],
    )
        .into_response()
}

#[derive(Default)]
struct OAuthLimits {
    tokens: Limits,
    registration: Mutex<Registrations>,
}

#[derive(Default)]
struct Registrations {
    hours: Window,
    days: Window,
    blocks: Window,
}

// Fixed windows, bounded even for a flood of distinct networks. New networks
// share overflow when full, without resetting any live counter.
#[derive(Default)]
struct Window {
    entries: HashMap<Option<IpAddr>, (u16, Instant)>,
    sweep: Option<Instant>,
}

impl Window {
    fn hit(&mut self, key: IpAddr, now: Instant, duration: u64, max: u16) -> Result<bool, u64> {
        if self.sweep.is_none_or(|deadline| deadline <= now) {
            self.entries.retain(|_, (_, end)| *end > now);
            self.sweep = Some(now + Duration::from_secs(5));
        }
        let key =
            (self.entries.len() < 10_000 || self.entries.contains_key(&Some(key))).then_some(key);
        let end = now + Duration::from_secs(duration);
        let entry = self.entries.entry(key).or_insert((0, end));
        if entry.1 <= now {
            *entry = (0, end);
        }
        if entry.0 >= max {
            return Err((entry.1 - now).as_secs_f64().ceil() as u64);
        }
        entry.0 += 1;
        Ok(entry.0 == max)
    }
}

impl Registrations {
    fn hit(&mut self, ip: IpAddr, now: Instant) -> Result<bool, u64> {
        let prefix = |bits| match ip.to_canonical() {
            IpAddr::V6(v) => IpAddr::V6(Ipv6Addr::from(u128::from(v) & (u128::MAX << bits))),
            v => v,
        };
        let network = prefix(64);
        let block = prefix(80);
        // A blocked /48 must not consume its /64s. Count it only once both
        // network limits allow the registration.
        if let Some(&(600, end)) = self.blocks.entries.get(&Some(block))
            && end > now
        {
            return Err((end - now).as_secs_f64().ceil() as u64);
        }
        self.hours.hit(network, now, 3600, 20)?;
        let last = self.days.hit(network, now, 86400, 300)?;
        Ok(self.blocks.hit(block, now, 86400, 600)? || last)
    }
}

async fn register(
    Extension(writer): Extension<Writer>,
    Extension(ip): Extension<IpAddr>,
    Extension(limits): Extension<Arc<OAuthLimits>>,
    req: Request,
) -> Response {
    let last = match limits.registration.lock().unwrap().hit(ip, Instant::now()) {
        Ok(last) => last,
        Err(wait) => return limited(wait, "Too many registrations. Try again later."),
    };
    let Ok(raw) = to_bytes(req.into_body(), BODY_LIMIT).await else {
        return (StatusCode::PAYLOAD_TOO_LARGE, CORS).into_response();
    };
    let Ok(input) =
        serde_json::from_slice::<Value>(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw))
    else {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "Body must be JSON.",
        );
    };
    let Value::Object(mut metadata) = input else {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "Body must be a JSON object.",
        );
    };
    metadata.retain(|key, _| {
        matches!(
            key.as_str(),
            "client_name"
                | "client_uri"
                | "redirect_uris"
                | "token_endpoint_auth_method"
                | "grant_types"
                | "response_types"
        )
    });
    run(
        writer,
        "oauth.register",
        json!({"metadata":metadata,"lastForDay":last}),
    )
    .await
}

fn form(raw: &[u8], is_json: bool, revoke: bool) -> Option<Map<String, Value>> {
    let allowed = |key: &str| {
        matches!(key, "client_id" | "client_secret")
            || if revoke {
                key == "token"
            } else {
                matches!(
                    key,
                    "grant_type"
                        | "code"
                        | "redirect_uri"
                        | "code_verifier"
                        | "scope"
                        | "refresh_token"
                )
            }
    };
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
    if is_json && !raw.is_empty() {
        let Value::Object(mut fields) = serde_json::from_slice(raw).ok()? else {
            return Some(Map::new());
        };
        fields.retain(|key, value| allowed(key) && value.is_string());
        return Some(fields);
    }
    let mut fields = Map::new();
    for (key, value) in form_urlencoded::parse(raw.strip_prefix(b"?").unwrap_or(raw)) {
        // RFC 6749, section 3.2: a parameter may appear only once here too.
        if allowed(&key)
            && fields
                .insert(key.into_owned(), Value::String(value.into_owned()))
                .is_some()
        {
            return None;
        }
    }
    Some(fields)
}

async fn credentials<const REVOKE: bool>(
    Extension(writer): Extension<Writer>,
    Extension(ip): Extension<IpAddr>,
    Extension(shared): Extension<Arc<Limits>>,
    Extension(limits): Extension<Arc<OAuthLimits>>,
    req: Request,
) -> Response {
    let limiter = if REVOKE { &*shared } else { &limits.tokens };
    if let Some(wait) = limiter.hit(Bucket::SignedOut(ip)) {
        return limited(wait, "Too many requests. Try again later.");
    }
    let (parts, body) = req.into_parts();
    let is_json = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.contains("application/json"));
    let Ok(raw) = to_bytes(body, BODY_LIMIT).await else {
        return (StatusCode::PAYLOAD_TOO_LARGE, CORS).into_response();
    };
    let Some(mut fields) = form(&raw, is_json, REVOKE) else {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Could not read the request body.",
        );
    };
    let mut headers = parts.headers.get_all(header::AUTHORIZATION).iter();
    if let Some(auth) = headers.next().and_then(|v| v.to_str().ok())
        && headers.next().is_none()
        && auth
            .split_ascii_whitespace()
            .next()
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("basic"))
    {
        fields.insert("basic".into(), Value::String(auth.into()));
    }
    run(
        writer,
        if REVOKE {
            "oauth.revoke"
        } else {
            "oauth.token"
        },
        Value::Object(fields),
    )
    .await
}

async fn run(writer: Writer, action: &str, data: Value) -> Response {
    let Some(pool) = writer.0 else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            "Temporarily unavailable.",
        );
    };
    let result = store::execute(&pool, action, &data)
        .await
        .unwrap_or_else(|response| response);
    operation_response(action, result)
}

fn operation_response(action: &str, mut result: Response) -> Response {
    let status = result.status();
    if status.is_server_error() {
        let message = match action {
            "oauth.register" => "Registration failed.",
            "oauth.revoke" => "Revocation failed.",
            _ => "Token request failed.",
        };
        return error(status, "server_error", message);
    }
    if action == "oauth.revoke" && status == StatusCode::OK {
        return (CORS, [(header::CACHE_CONTROL, "no-store")], StatusCode::OK).into_response();
    }
    let retry = result.headers_mut().remove(header::RETRY_AFTER);
    result.headers_mut().clear();
    result.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    if status == StatusCode::TOO_MANY_REQUESTS
        && let Some(retry) = retry
    {
        result.headers_mut().insert(header::RETRY_AFTER, retry);
    }
    if action == "oauth.token" && status == StatusCode::UNAUTHORIZED {
        result.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Basic realm=\"kamille\""),
        );
    }
    oauth_response(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    async fn body(response: Response) -> String {
        String::from_utf8(to_bytes(response.into_body(), 4096).await.unwrap().to_vec()).unwrap()
    }

    #[tokio::test]
    async fn browser_discovery_and_preflight_do_not_need_a_session() {
        let app = routes();
        for path in [
            "/.well-known/oauth-protected-resource",
            "/.well-known/oauth-protected-resource/mcp/",
            "/.well-known/oauth-authorization-server",
            "/.well-known/openid-configuration",
        ] {
            let response = discovery(path.parse().unwrap()).await;
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "public, max-age=3600"
            );
            assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
            let metadata: Value = serde_json::from_str(&body(response).await).unwrap();
            if path.contains("protected-resource") {
                assert_eq!(
                    metadata["resource"],
                    format!("{}/mcp", kamille_api::origin::api())
                );
                assert_eq!(
                    metadata["authorization_servers"],
                    json!([kamille_api::origin::api()])
                );
            } else {
                assert_eq!(metadata["issuer"], kamille_api::origin::api());
                assert_eq!(
                    metadata["code_challenge_methods_supported"],
                    json!(["S256"])
                );
                assert_eq!(metadata["response_types_supported"], json!(["code"]));
            }
        }
        assert_eq!(
            discovery("/.well-known/other".parse().unwrap())
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        // Work with a closed pool. No worker or DB access for OPTIONS.
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app: Router = app.with_state(pool);
        for path in [
            "/.well-known/oauth-authorization-server",
            "/oauth/register",
            "/oauth/token",
            "/oauth/revoke",
        ] {
            let req = Request::builder()
                .method("OPTIONS")
                .uri(path)
                .body(Body::empty())
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::NO_CONTENT);
            assert_eq!(
                res.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS],
                "Authorization, Content-Type, MCP-Protocol-Version"
            );
            assert_eq!(res.headers()[header::ACCESS_CONTROL_MAX_AGE], "86400");
        }
    }

    #[tokio::test]
    async fn authorization_never_redirects_to_the_supplied_destination() {
        let uri = "/oauth/authorize?state=a%26b&client_id=first&redirect_uri=https%3A%2F%2Fexample.com&approve=true&client_secret=x".parse().unwrap();
        let response = consent_redirect(&authorize_params(&uri).unwrap());
        assert_eq!(response.status(), StatusCode::FOUND);
        assert_eq!(
            response.headers()[header::LOCATION],
            "/oauth/consent?client_id=first&redirect_uri=https%3A%2F%2Fexample.com&state=a%26b"
        );
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let denied = error_page(StatusCode::BAD_REQUEST, "<script>&");
        assert!(!denied.headers().contains_key(header::LOCATION));
        assert!(body(denied).await.contains("&lt;script&gt;&amp;"));
    }

    #[tokio::test]
    async fn authorization_refuses_a_repeated_parameter_on_its_own_page() {
        // Without a database, a request that is read successfully gets 503.
        let send = |query: String| {
            authorize(
                Extension(Writer(None)),
                Extension("192.0.2.4".parse().unwrap()),
                Extension(Arc::new(Limits::default())),
                format!("/oauth/authorize?{query}").parse().unwrap(),
            )
        };
        let query = format!(
            "client_id=app&redirect_uri=https%3A%2F%2Fclient.example%2Fcallback&response_type=code&scope=read&state=a&code_challenge={}&code_challenge_method=S256",
            "b".repeat(43)
        );
        let once = send(query.clone()).await;
        assert_eq!(once.status(), StatusCode::SERVICE_UNAVAILABLE);
        for name in AUTHORIZE_FIELDS.into_iter().chain(["other"]) {
            let refused = send(format!("{query}&{name}=x&{name}=y")).await;
            assert_eq!(refused.status(), StatusCode::BAD_REQUEST, "{name}");
            assert!(!refused.headers().contains_key(header::LOCATION));
            assert_eq!(refused.headers()[header::CACHE_CONTROL], "no-store");
            assert!(body(refused).await.contains("may appear only once"));
        }
    }

    #[test]
    fn credentials_are_endpoint_specific_and_basic_cannot_come_from_a_form() {
        let fields = form(
            b"client_id=two&basic=spoof&code=a%2Bb&token=other&token=ignored",
            false,
            false,
        )
        .unwrap();
        assert_eq!(
            Value::Object(fields),
            json!({"client_id":"two","code":"a+b"})
        );
        for revoke in [false, true] {
            assert!(form(b"client_id=one&client_id=two", false, revoke).is_none());
        }
        let fields = form(
            br#"{"basic":"spoof","client_id":7,"scope":"read","token":"secret"}"#,
            true,
            true,
        )
        .unwrap();
        assert_eq!(Value::Object(fields), json!({"token":"secret"}));
        assert!(form(b"{", true, true).is_none());
    }

    #[tokio::test]
    async fn authorization_and_revoke_share_a_budget_while_token_is_independent() {
        let shared = Arc::new(Limits::default());
        let limits = Arc::new(OAuthLimits::default());
        let ip = "2001:db8:10:20::1".parse().unwrap();
        for _ in 0..60 {
            assert!(shared.hit(Bucket::SignedOut(ip)).is_none());
        }
        let peer = Extension("2001:db8:10:20::2".parse().unwrap());
        let auth = authorize(
            Extension(Writer(None)),
            peer,
            Extension(shared.clone()),
            Uri::default(),
        )
        .await;
        assert_eq!(auth.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            auth.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        let request = || {
            Request::builder()
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{"))
                .unwrap()
        };
        let revoke = credentials::<true>(
            Extension(Writer(None)),
            peer,
            Extension(shared.clone()),
            Extension(limits.clone()),
            request(),
        )
        .await;
        assert_eq!(revoke.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(revoke.headers().contains_key(header::RETRY_AFTER));
        let token = credentials::<false>(
            Extension(Writer(None)),
            peer,
            Extension(shared),
            Extension(limits),
            request(),
        )
        .await;
        assert_eq!(token.status(), StatusCode::BAD_REQUEST);
        assert!(body(token).await.contains("invalid_request"));
    }

    #[tokio::test]
    async fn invalid_registration_bodies_count_before_any_job_is_submitted() {
        let limits = Arc::new(OAuthLimits::default());
        let send = |raw: &'static str| {
            register(
                Extension(Writer(None)),
                Extension("192.0.2.4".parse().unwrap()),
                Extension(limits.clone()),
                Request::new(Body::from(raw)),
            )
        };
        for i in 0..20 {
            let response = send(if i % 2 == 0 { "{" } else { "[]" }).await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
            assert!(body(response).await.contains("invalid_client_metadata"));
        }
        let blocked = send("{}").await;
        assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(blocked.headers().contains_key(header::RETRY_AFTER));
        assert!(body(blocked).await.contains("temporarily_unavailable"));
    }

    #[test]
    fn registration_windows_limit_each_network_and_its_parent_block() {
        let now = Instant::now();
        let mut limits = Registrations::default();
        for i in 0..300 {
            let time = now + Duration::from_secs(i / 20 * 3600);
            let ip = format!("2001:db8:1:1::{i}").parse().unwrap();
            assert_eq!(limits.hit(ip, time), Ok(i == 299));
            if i % 20 == 19 {
                assert_eq!(limits.hit(ip, time), Err(3600));
            }
        }
        let ip = "2001:db8:1:1::1".parse().unwrap();
        let later = now + Duration::from_secs(15 * 3600);
        assert_eq!(limits.hit(ip, later), Err(9 * 3600));
        for i in 2..302 {
            let addr = format!("2001:db8:1:{i}::1").parse().unwrap();
            assert_eq!(limits.hit(addr, later), Ok(i == 301));
        }
        assert_eq!(
            limits.hit("2001:db8:1:ffff::1".parse().unwrap(), later),
            Err(9 * 3600)
        );
        assert_eq!(
            limits.hit("2001:db8:2::1".parse().unwrap(), later),
            Ok(false)
        );
        assert_eq!(limits.hit(ip, now + Duration::from_secs(86400)), Ok(false));
    }

    #[tokio::test]
    async fn token_challenge_is_local_and_revoke_never_reveals_a_body() {
        let unauthorized = || {
            (
                StatusCode::UNAUTHORIZED,
                [(header::LOCATION, "https://example.com")],
                "error",
            )
                .into_response()
        };
        let token = operation_response("oauth.token", unauthorized());
        assert_eq!(
            token.headers()[header::WWW_AUTHENTICATE],
            "Basic realm=\"kamille\""
        );
        assert_eq!(token.headers()[header::PRAGMA], "no-cache");
        assert_eq!(token.headers()[header::CACHE_CONTROL], "no-store");
        assert!(!token.headers().contains_key(header::LOCATION));
        let denied = operation_response("oauth.revoke", unauthorized());
        assert!(!denied.headers().contains_key(header::WWW_AUTHENTICATE));
        let ok = operation_response("oauth.revoke", "hidden".into_response());
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(body(ok).await, "");
    }
}
