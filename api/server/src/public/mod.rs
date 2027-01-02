//! The HTTP routes of the API. Only mount handlers whose input and output
//! match the client contract.
// By feature, as in main.rs.

// The server itself, or several features
mod app_home;
mod bootstrap;
mod browser;
#[cfg(test)]
mod busy_reads;
mod external;
mod features;
mod files;
#[cfg(test)]
mod inventory;
#[cfg(test)]
mod logs;
mod mcp;
mod media;
mod network;
pub(crate) mod notifications;
#[cfg(test)]
mod path_rules;
mod picture_changes;
mod preferences;
mod readiness;
mod streak;
mod uploads;
mod week;
use kamille_api::integration_key as crypto;

// connections
mod app_connections;
pub(crate) mod integrations;

// books
mod app_books;

// watching
mod app_watching;

// imports
pub(crate) mod app_imports;

// social
mod app_social;
pub(crate) mod social;

// fitness
pub(crate) mod app_fitness;
mod fitness;

// nutrition
pub(crate) mod app_nutrition;
mod nutrition_routes;
pub(crate) use nutrition_routes::food_picture_work;

// productivity
mod app_tasks;
mod lane;
mod task_reads;
mod task_routes;
mod todoist_webhook;
pub(crate) use task_routes::{comments::display as display_comment, history as task_history};

// identity
mod account;
pub(crate) mod app_account;
mod app_connectors;
mod connectors;
mod consent;
mod oauth;

// The modules of one feature are named where they are used.
use crate::{User, database, mobile, settings};
use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    extract::{ConnectInfo, FromRequestParts, MatchedPath, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, patch},
};
use kamille_api::identity::{CheckError, Identity, Session};
use kamille_api::jobs::Runtime;
pub(crate) use kamille_platform::{input::account_day, request::Writer};
// Handlers reach these by their earlier paths.
use kamille_platform::{
    contract::{self, Contract, Repeat},
    input::{self, self as effects},
    limits::{Bucket, Limits},
    request::{AppSession, SignIn},
};
use sqlx::PgPool;
use std::{
    net::SocketAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

#[derive(Clone)]
struct Access {
    identity: Arc<Identity>,
    limits: Arc<Limits>,
    proxies: Arc<network::Proxies>,
}

fn task_api() -> Router<PgPool> {
    task_routes::routes()
        .route("/api/tasks", get(task_reads::list))
        .route("/api/tasks/projects", get(task_reads::projects))
        .route("/api/tasks/sections", get(crate::tasks::sections))
        .route("/api/tasks/search", get(crate::mobile_tasks::web_search))
        .route("/api/tasks/{id}", get(crate::task_views::task))
        .route("/api/tasks/labels", get(crate::tasks::labels))
        .route("/api/tasks/filters", get(crate::tasks::filters))
        .route("/api/tasks/view-options", get(crate::tasks::view_options))
}

/// The routes of the website behind the sign-in.
fn website(pool: &PgPool, access: &Access, identity: &Arc<Identity>) -> Router<PgPool> {
    Router::new()
        .route(
            "/api/streak",
            get(streak::read).route_layer(middleware::from_fn(reads::<false>)),
        )
        .route(
            "/api/integrations/strava/stored",
            get(crate::stored_reads::stored_strava),
        )
        .merge(uploads::routes())
        .merge(picture_changes::routes())
        .merge(
            media::routes()
                .layer(Extension(pool.clone()))
                .route_layer(middleware::from_fn(reads::<false>)),
        )
        .merge(features::web())
        // fitness
        .merge(fitness::routes().route_layer(middleware::from_fn(reads::<false>)))
        .merge(
            account::routes()
                .layer(Extension(identity.clone()))
                .layer(Extension(access.limits.clone()))
                .merge(crate::account::routes())
                // social
                .merge(social::routes())
                // The server itself
                .route("/api/notifications", get(crate::notice_reads::list))
                .route(
                    "/api/notifications/unread-count",
                    get(settings::unread_count),
                )
                .route("/api/settings/social", get(settings::social))
                .route_layer(middleware::from_fn(reads::<false>)),
        )
        .route(
            "/api/notifications/summary",
            axum::routing::post(external::summary),
        )
        // identity
        .merge(connectors::routes())
        // connections
        .merge(integrations::routes().layer(Extension(access.limits.clone())))
        // identity
        .route("/api/oauth/consent", axum::routing::post(consent::post))
        // The server itself
        .merge(week::routes().route_layer(middleware::from_fn(reads::<false>)))
        // The server itself
        .route(
            "/api/notifications/read",
            axum::routing::post(notifications::read),
        )
        // connections
        .route(
            "/api/integrations/github/sharing",
            get(crate::connection_reads::github_sharing),
        )
        // productivity
        .route(
            "/api/integrations/github/activity",
            get(crate::github_reads::activity),
        )
        .merge(task_api().route_layer(middleware::from_fn(reads::<false>)))
        // nutrition
        .merge(nutrition_routes::routes().route_layer(middleware::from_fn(reads::<false>)))
        // fitness
        .route(
            "/api/fitness/preferences",
            get(settings::fitness)
                .post(preferences::fitness)
                .route_layer(middleware::from_fn(reads::<false>)),
        )
        // The server itself
        .route(
            "/api/settings/notifications",
            patch(preferences::notifications::<false>),
        )
}

/// The routes of the app behind the sign-in.
fn phone(access: &Access, identity: &Arc<Identity>) -> Router<PgPool> {
    let unknown = || async { crate::not_found("There is nothing at this address.") };
    Router::new()
        .route("/api/v1", axum::routing::any(unknown))
        .route("/api/v1/", axum::routing::any(unknown))
        .route("/api/v1/{*path}", axum::routing::any(unknown))
        .merge(
            app_account::routes()
                .layer(Extension(identity.clone()))
                .layer(Extension(access.limits.clone()))
                .route(
                    "/api/v1/notifications/unread-count",
                    get(mobile::unread_count),
                )
                .route_layer(middleware::from_fn(reads::<true>)),
        )
        // books
        .merge(app_books::routes().route_layer(middleware::from_fn(reads::<true>)))
        // imports
        .merge(app_imports::routes().route_layer(middleware::from_fn(reads::<true>)))
        // identity
        .merge(app_connectors::routes())
        // connections
        .merge(app_connections::routes())
        // fitness
        .merge(app_fitness::routes().layer(Extension(access.limits.clone())))
        // The server itself
        .merge(app_home::routes())
        .merge(features::app(access))
        // nutrition
        .merge(app_nutrition::routes().route_layer(middleware::from_fn(reads::<true>)))
        // social
        .merge(app_social::routes())
        // productivity
        .route("/api/v1/github/activity", get(crate::github_reads::app))
        .merge(app_tasks::routes().route_layer(middleware::from_fn(reads::<true>)))
        // watching
        .merge(app_watching::routes().route_layer(middleware::from_fn(reads::<true>)))
        // fitness
        .route(
            "/api/v1/fitness/preferences",
            get(mobile::fitness_preferences).route_layer(middleware::from_fn(reads::<true>)),
        )
        // The server itself
        .route(
            "/api/v1/settings/notifications",
            patch(preferences::notifications::<true>),
        )
        // nutrition
        .route(
            "/api/v1/nutrition/foods/recent",
            get(crate::mobile_nutrition::recent_foods)
                .route_layer(middleware::from_fn(reads::<true>)),
        )
}

pub fn router(
    pool: PgPool,
    writer: Option<PgPool>,
    identity: Arc<Identity>,
) -> Result<Router, &'static str> {
    let access = Access {
        identity: identity.clone(),
        limits: Arc::default(),
        proxies: Arc::new(network::Proxies::load()?),
    };
    let web = website(&pool, &access, &identity).route_layer(middleware::from_fn_with_state(
        access.clone(),
        authenticated::<false>,
    ));
    let web = web.merge(
        Router::new()
            .route("/api/dashboard/bootstrap", get(bootstrap::get))
            .route_layer(middleware::from_fn_with_state(
                access.clone(),
                authenticated::<false>,
            ))
            .route_layer(middleware::from_fn(bootstrap::guard)),
    );
    let mobile = phone(&access, &identity).route_layer(middleware::from_fn_with_state(
        access.clone(),
        authenticated::<true>,
    ));

    let views = Router::new()
        .route("/api/files/{fileId}/view", get(files::view))
        .route("/api/profile/address", get(social::address))
        .route("/api/social/profile/{username}", get(social::profile))
        .route_layer(middleware::from_fn(reads::<false>))
        .route("/api/oauth/consent", get(consent::get))
        .layer(Extension(pool.clone()))
        .with_state(access.clone());
    let readiness = Arc::new(readiness::Readiness::default());
    let router = web
        .merge(views)
        .merge(external::routes().layer(Extension(access.limits.clone())))
        // productivity
        .merge(todoist_webhook::routes())
        .merge(mobile)
        .merge(mcp::routes().layer(Extension(pool.clone())))
        .merge(oauth::routes().layer(Extension(access.limits.clone())))
        .layer(Extension(Writer(writer.clone())))
        .route(
            "/readyz",
            get(move |State(pool): State<PgPool>, uri: Uri| async move {
                let standalone = writer.is_some() && kamille_api::jobs::schedules::standalone();
                // Look at the workers on every request. That costs nothing.
                if (!standalone || healthy())
                    && readiness
                        .get(readiness::fresh(&uri), || {
                            connected(pool, writer, identity, standalone)
                        })
                        .await
                {
                    StatusCode::OK
                } else {
                    StatusCode::SERVICE_UNAVAILABLE
                }
            }),
        )
        .with_state(pool)
        .merge(access.identity.clone().direct_auth_routes())
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(access, boundary));
    let site = kamille_api::origin::public();
    Ok(if kamille_api::origin::api() == site {
        router
    } else {
        router.layer(middleware::from_fn_with_state(site, browser::serve))
    })
}

/// A GET here can be sent again without harm when the database was busy. Some do
/// save something, such as empty settings, newer details of a film or a longer
/// session, but twice is the same as once. Do not put a GET under this that
/// completes a sign-in or a connection: its code works once. So give it only to a router
/// in which every GET can be sent again. It also replaces what a handler says itself, so a
/// GET that has to say `CheckFirst` must stay outside.
async fn reads<const APP: bool>(request: Request, next: Next) -> Response {
    let read = request.method().is_safe();
    let reply = next.run(request).await;
    let contract = if APP { Contract::App } else { Contract::Web };
    if !read {
        return reply;
    }
    let reply = contract.repeat(reply, Repeat::Safe);
    #[cfg(test)]
    let reply = busy_reads::mark(reply);
    reply
}

/// Whether each database login still has the rights and schema it needs.
async fn connected(
    pool: PgPool,
    writer: Option<PgPool>,
    identity: Arc<Identity>,
    standalone: bool,
) -> bool {
    let deadline = std::time::Instant::now() + readiness::STATEMENTS;
    let check = async {
        if let Some(writer) = &writer {
            let mut tx = database::until(writer, deadline).await?;
            let ready = crate::writer_db::ready(&mut *tx).await?;
            drop(tx);
            if !ready {
                return Ok(false);
            }
            if !standalone {
                let mut tx = database::until(&pool, deadline).await?;
                let recent = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM public.kamille_api_effect_pulse
                     WHERE seen_at > statement_timestamp()-interval '30 seconds')",
                )
                .persistent(*database::PREPARE)
                .fetch_one(&mut *tx)
                .await?;
                if !recent {
                    return Ok(false);
                }
            }
        }
        let mut tx = database::until(&pool, deadline).await?;
        database::ready(&mut *tx).await
    };
    check.await.unwrap_or(false) && identity.available(deadline).await
}

/// For a page that also works without a session, when the check of one failed.
fn unchecked(e: CheckError, otherwise: crate::ApiError) -> crate::ApiError {
    match e {
        CheckError::Busy => crate::ApiError::Busy(Contract::Web, Repeat::Safe),
        _ => otherwise,
    }
}

struct Principal<const APP: bool> {
    session: Session,
    cookies: HeaderMap,
    profile: serde_json::Value,
}

impl<const APP: bool> FromRequestParts<Access> for Principal<APP> {
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, access: &Access) -> Result<Self, Response> {
        let contract = if APP { Contract::App } else { Contract::Web };
        let result = access
            .identity
            .session_for_request(
                &parts.headers,
                APP,
                (APP && matches!(
                    parts.uri.path(),
                    "/api/v1/settings/account-deletion" | "/api/v1/settings"
                )) || !APP
                    && matches!(
                        parts.uri.path(),
                        "/api/dashboard/bootstrap"
                            | "/api/account/delete"
                            | "/api/muse/token"
                            | "/api/oauth/consent"
                            | "/api/profile/update"
                            | "/api/settings/notifications"
                    ),
            )
            .await
            .map_err(|e| match e {
                // The request has not reached its route yet.
                CheckError::Busy => contract.busy(Repeat::Safe),
                _ => contract.error(StatusCode::SERVICE_UNAVAILABLE),
            })?;
        let Some((session, cookies, profile)) = result else {
            let peer = parts
                .extensions
                .get::<std::net::IpAddr>()
                .ok_or_else(|| contract.error(StatusCode::SERVICE_UNAVAILABLE))?;
            if let Some(wait) = access.limits.hit(Bucket::SignedOut(*peer)) {
                return Err(contract.limited(wait));
            }
            if !APP && parts.method == Method::GET {
                match parts
                    .extensions
                    .get::<MatchedPath>()
                    .map(MatchedPath::as_str)
                {
                    Some("/api/recipes/{id}") => {
                        return Err(crate::ApiError::not_found("Recipe not found").into_response());
                    }
                    Some("/api/recipes/{id}/photo") => {
                        return Err(crate::ApiError::not_found("File not found").into_response());
                    }
                    _ => {}
                }
            }
            return Err(contract.error(StatusCode::UNAUTHORIZED));
        };
        if parts.uri.path() == "/api/v1/apple-health/batches"
            && let Some(wait) = access
                .limits
                .hit(Bucket::HealthBatch(session.user_id.clone()))
        {
            return Err(contract.limited(wait));
        }
        if (parts.uri.path() == "/api/integrations/hevy/connect"
            || (parts.method == Method::PUT
                && parts.uri.path() == "/api/v1/fitness/connections/hevy"))
            && let Some(wait) = access.limits.hit(Bucket::Hevy(session.user_id.clone()))
        {
            return Err(contract.limited(wait));
        }
        if parts.uri.path() == "/api/weather/places"
            && let Some(wait) = access.limits.hit(Bucket::Places(session.user_id.clone()))
        {
            return Err(contract.limited(wait));
        }
        if parts.uri.path() == "/api/uploads/complete"
            && let Some(wait) = access.limits.hit(Bucket::Complete(session.user_id.clone()))
        {
            return Err(contract.limited(wait));
        }
        let key = if matches!(parts.method, Method::GET | Method::HEAD) {
            Bucket::Read(session.user_id.clone())
        } else {
            Bucket::Write(session.user_id.clone())
        };
        if let Some(wait) = access.limits.hit(key) {
            let mut response = contract.limited(wait);
            response.headers_mut().extend(cookies);
            return Err(response);
        }
        if parts.uri.path() != "/api/tasks/changes"
            && access
                .limits
                .hit(Bucket::Active(session.user_id.clone()))
                .is_none()
        {
            access.identity.record_active(&session.user_id).await;
        }
        Ok(Self {
            session,
            cookies,
            profile,
        })
    }
}

async fn authenticated<const APP: bool>(
    principal: Principal<APP>,
    mut req: Request,
    next: Next,
) -> Response {
    req.extensions_mut().insert(User {
        id: principal.session.user_id.clone(),
    });
    if APP {
        req.extensions_mut().insert(AppSession::after_sign_in(
            principal.session.session_id.clone(),
            principal.session.created_at.and_utc().timestamp_millis(),
        ));
    }
    if !principal.profile.is_null() {
        req.extensions_mut().insert(SignIn::after_sign_in(
            principal.session.session_id.clone(),
            principal.session.created_at.and_utc().timestamp_millis() + 900000,
        ));
        req.extensions_mut()
            .insert(bootstrap::Account(principal.profile));
    }
    let req_method = req.method().clone();
    let erasing = req_method == Method::POST && req.uri().path() == "/api/account/delete";
    let streak_writer = req
        .extensions()
        .get::<Writer>()
        .and_then(|w| w.0.clone())
        .filter(|_| streak::counts(&req_method, req.uri().path()));
    let contract = if APP { Contract::App } else { Contract::Web };
    let mut response = contract.business_response(req_method, next.run(req).await);
    if erasing && response.status().is_success() {
        return response;
    }
    if let Some(writer) = streak_writer
        && response.status().is_success()
        && !response.headers().contains_key("idempotency-replayed")
    {
        streak::remember(&writer, &principal.session.user_id).await;
    }
    // Session renewal may set its own cookie alongside an OAuth state cookie.
    for cookie in principal.cookies.get_all(header::SET_COOKIE) {
        response
            .headers_mut()
            .append(header::SET_COOKIE, cookie.clone());
    }
    for (name, value) in &principal.cookies {
        if name != header::SET_COOKIE {
            response.headers_mut().insert(name, value.clone());
        }
    }
    response
}

async fn boundary(
    State(access): State<Access>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    let start = std::time::Instant::now();
    let route = req.extensions().get::<MatchedPath>().cloned();
    let method = req.method().clone();
    let contract = Contract::for_path(req.uri().path());
    let is_mcp = req.uri().path() == "/mcp";
    let discovery = req.uri().path().starts_with("/.well-known/");
    let protocol = discovery
        || matches!(
            req.uri().path(),
            "/mcp" | "/oauth/authorize" | "/oauth/token" | "/oauth/register" | "/oauth/revoke"
        );
    let mut response = tokio::time::timeout(
        Duration::from_secs(45),
        dispatch(access, peer, req, next, contract),
    )
    .await
    .unwrap_or_else(|_| {
        if is_mcp {
            mcp::internal()
        } else {
            contract.error(StatusCode::GATEWAY_TIMEOUT)
        }
    });
    // Preserve the JSON error shape from business handlers (including the
    // empty live-workout response) while normalizing the public media type.
    if !protocol && response.status().is_client_error() {
        match response
            .headers()
            .get(header::CONTENT_TYPE)
            .map(|h| h.as_bytes())
        {
            Some(b"application/json") => {}
            Some(b"application/json;charset=utf-8") => {
                response.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                );
            }
            _ => {
                // Never return extractor diagnostics or a bare framework 404/405.
                let allow = response.headers_mut().remove(header::ALLOW);
                response = contract.error(response.status());
                if let Some(value) = allow {
                    response.headers_mut().insert(header::ALLOW, value);
                }
            }
        }
    }
    let preserve_redirect =
        response.status() == StatusCode::FOUND && response.headers().contains_key(header::LOCATION);
    let h = response.headers_mut();
    let streaming = h
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"text/event-stream"));
    if !(preserve_redirect || streaming || protocol) || !h.contains_key(header::CACHE_CONTROL) {
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    expire_partitioned(h);
    tracing::info!(
        route = route.as_ref().map_or("unknown", MatchedPath::as_str),
        method = match method {
            Method::GET
            | Method::PUT
            | Method::DELETE
            | Method::PATCH
            | Method::POST
            | Method::HEAD
            | Method::OPTIONS => method.as_str(),
            _ => "other",
        },
        status = response.status().as_u16(),
        duration_ms = start.elapsed().as_millis() as u64,
        "public request"
    );
    response
}

async fn dispatch(
    access: Access,
    peer: SocketAddr,
    req: Request,
    next: Next,
    contract: Contract,
) -> Response {
    let (mut parts, body) = req.into_parts();
    if let Some(token) = parts.uri.path().strip_prefix("/api/auth/reset-password/")
        && !token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return contract.error(StatusCode::NOT_FOUND);
    }
    let h = &mut parts.headers;
    // Health probes have no client and may be sent by the proxy itself.
    if parts.uri.path() == "/readyz" {
        return next.run(Request::from_parts(parts, body)).await;
    }
    let Some(client) = access.proxies.resolve(peer.ip(), h) else {
        return contract.error(StatusCode::BAD_REQUEST);
    };
    parts.extensions.insert(client);
    // Discard all forwarding and internal headers before authentication.
    let mut allowed = HeaderMap::new();
    for name in [
        "origin",
        "cookie",
        "authorization",
        "user-agent",
        "content-type",
        "sec-fetch-site",
        "sec-fetch-mode",
        "sec-fetch-dest",
        "x-kamille-client",
        "x-kamille-device",
        "idempotency-key",
        "x-todoist-hmac-sha256",
        "accept",
        "content-length",
        "mcp-protocol-version",
    ] {
        for value in h.get_all(name) {
            allowed.append(name, value.clone());
        }
    }
    *h = allowed;
    if parts.method == Method::HEAD {
        return contract.error(StatusCode::METHOD_NOT_ALLOWED);
    }
    if matches!(
        parts.uri.path(),
        "/mcp" | "/oauth/authorize" | "/oauth/token" | "/oauth/register" | "/oauth/revoke"
    ) {
        h.remove(header::COOKIE);
        return next.run(Request::from_parts(parts, body)).await;
    }
    if parts.uri.path() == "/api/auth/get-session"
        && let Some(wait) = access
            .limits
            .hit_visitor(Bucket::Session(client), || access.identity.signed_token(h))
    {
        return contract.limited(wait);
    }
    // These endpoints accept no session credentials. Each checks its own
    // provider token, signature or scheduler secret before doing any work.
    if parts.method == Method::POST
        && matches!(
            parts.uri.path(),
            "/api/internal/summary-emails"
                | "/api/integrations/strava/webhook/callback"
                | "/api/integrations/todoist/webhook"
        )
    {
        h.remove(header::COOKIE);
        return next.run(Request::from_parts(parts, body)).await;
    }
    if parts.method != Method::GET && parts.method != Method::OPTIONS {
        if h.get_all(header::ORIGIN).iter().count() > 1
            || h.get_all("sec-fetch-site").iter().count() > 1
            || (matches!(contract, Contract::Web)
                && (!h
                    .get(header::ORIGIN)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| kamille_api::origin::accepts(access.identity.origin(), v))
                    || h.get("sec-fetch-site").is_some_and(|v| v == "cross-site")))
        {
            return contract.error(StatusCode::FORBIDDEN);
        }
        // Client JSON extractors read bounded business requests after auth.
        if !matches!(contract, Contract::Auth) {
            return next.run(Request::from_parts(parts, body)).await;
        }
        // Bound chunked auth requests too, including endpoints that ignore bodies.
        let Ok(bytes) = to_bytes(body, 65536).await else {
            return contract.error(StatusCode::PAYLOAD_TOO_LARGE);
        };
        return next
            .run(Request::from_parts(parts, Body::from(bytes)))
            .await;
    }
    next.run(Request::from_parts(parts, body)).await
}

// Match legacy-partitioned-cookies.ts. Older browsers must see the new
// cookie last. Remove after 2027-03-01.
fn expire_partitioned(headers: &mut HeaderMap) {
    if !headers.get_all(header::SET_COOKIE).iter().any(|v| {
        v.as_bytes()
            .starts_with(b"__Secure-better-auth.session_token=")
    }) {
        return;
    }
    let cookies: Vec<_> = headers
        .get_all(header::SET_COOKIE)
        .iter()
        .cloned()
        .collect();
    headers.remove(header::SET_COOKIE);
    for name in ["session_token", "session_data", "dont_remember"] {
        let expiry = format!(
            "__Secure-better-auth.{name}=; Max-Age=0; Path=/; Secure; HttpOnly; SameSite=None; Partitioned"
        );
        headers.append(header::SET_COOKIE, expiry.parse().unwrap());
    }
    for cookie in cookies {
        headers.append(header::SET_COOKIE, cookie);
    }
}

type Watch = Box<dyn Fn() -> bool + Send + Sync>;
static WORKERS: OnceLock<Vec<Watch>> = OnceLock::new();

pub(crate) fn register_workers(jobs: &Runtime, pictures: Option<&Runtime>, push: Option<&Runtime>) {
    let mut checks = jobs.health();
    for runtime in [pictures, push].into_iter().flatten() {
        checks.extend(runtime.health());
    }
    tracing::info!(
        checks = checks.len(),
        push = push.is_some(),
        pictures = pictures.is_some(),
        "background workers registered"
    );
    let _ = WORKERS.set(checks);
}

fn all_running(checks: &[Watch]) -> bool {
    !checks.is_empty() && checks.iter().all(|check| check())
}

pub(crate) fn healthy() -> bool {
    WORKERS.get().is_some_and(|checks| all_running(checks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_sign_in_check_tells_handlers_about_the_session() {
        use serde_json::{Value, json};
        use tower::ServiceExt;
        async fn seen<const APP: bool>(profile: Value) -> Value {
            let signed_in = chrono::DateTime::from_timestamp_millis(1_700_000_000_123)
                .unwrap()
                .naive_utc();
            let principal = move || Principal::<APP> {
                session: Session {
                    user_id: "sam".into(),
                    session_id: "session-of-sam".into(),
                    created_at: signed_in,
                    // Neither of these may stand in for the time of the sign-in.
                    expires_at: signed_in + chrono::Duration::days(30),
                    updated_at: signed_in + chrono::Duration::days(1),
                },
                cookies: HeaderMap::new(),
                profile: profile.clone(),
            };
            let handler = |req: Request| async move {
                let all = req.extensions();
                axum::Json(json!({
                    "user": all.get::<User>().map(|u| &u.id),
                    "app": all.get::<AppSession>().map(|s| (s.id(), s.signed_in_at())),
                    "web": all.get::<SignIn>().map(|s| (s.id(), s.until())),
                }))
            };
            let check = move |req: Request, next: Next| authenticated(principal(), req, next);
            let app: Router = Router::new()
                .route("/", get(handler))
                .layer(axum::middleware::from_fn(check));
            let response = app
                .oneshot(Request::get("/").body(Body::empty()).unwrap())
                .await
                .unwrap();
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            serde_json::from_slice(&body).unwrap()
        }
        let app = json!(["session-of-sam", 1_700_000_000_123_i64]);
        // A sign-in counts as recent for 15 minutes.
        let web = json!(["session-of-sam", 1_700_000_900_123_i64]);
        let profile = json!({"id": "sam"});
        assert_eq!(
            seen::<true>(profile.clone()).await,
            json!({"user": "sam", "app": app, "web": web})
        );
        assert_eq!(
            seen::<false>(profile).await,
            json!({"user": "sam", "app": null, "web": web})
        );
        // Only some routes load the profile.
        assert_eq!(
            seen::<true>(Value::Null).await,
            json!({"user": "sam", "app": app, "web": null})
        );
    }

    #[test]
    fn standalone_requires_registered_and_running_workers() {
        assert!(!all_running(&[]));
        assert!(!all_running(&[Box::new(|| true), Box::new(|| false)]));
        assert!(all_running(&[Box::new(|| true), Box::new(|| true)]));
    }

    #[tokio::test]
    async fn a_signed_token_counts_where_a_network_has_no_window() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use hmac::{Hmac, Mac};
        use tower::ServiceExt;
        const SECRET: &[u8] = b"synthetic-router-test-signing-secret";
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let cookie = kamille_api::identity::CookieName::LocalHttp;
        let identity = Arc::new(Identity::new(pool.clone(), SECRET, cookie).unwrap());
        let app = router(pool, None, identity).unwrap();
        let ask = |path: &'static str, network: u16, token: &str| {
            let ip: std::net::IpAddr = format!("2001:db8:1:{network:x}::1").parse().unwrap();
            let request = Request::get(path)
                .header(header::COOKIE, format!("better-auth.session_token={token}"))
                .extension(ConnectInfo(SocketAddr::from((ip, 1))))
                .body(Body::empty())
                .unwrap();
            let app = app.clone();
            async move { app.oneshot(request).await.unwrap().status().as_u16() }
        };
        let signed = |token: &str| {
            let mut mac = Hmac::<sha2::Sha256>::new_from_slice(SECRET).unwrap();
            mac.update(token.as_bytes());
            format!("{token}.{}", STANDARD.encode(mac.finalize().into_bytes()))
        };
        let (session, consent) = ("/api/auth/get-session", "/api/oauth/consent");
        // The windows of one site, then the one that the rest of it shares.
        for network in 0..256 {
            assert_eq!(ask(session, network, "unsigned").await, 200);
        }
        for (path, limit) in [(session, 300), (consent, 60)] {
            for _ in 0..limit {
                assert_ne!(ask(path, 999, "unsigned").await, 429);
            }
            assert_eq!(ask(path, 999, "unsigned").await, 429);
            // Past the limit, a token gets as far as the database, which is off.
            for _ in 0..limit {
                assert_eq!(ask(path, 999, &signed("a")).await, 503);
            }
            assert_eq!(ask(path, 999, &signed("a")).await, 429);
            assert_eq!(ask(path, 999, &signed("b")).await, 503);
        }
    }
}
