use super::*;
use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{Method, header},
    middleware::{self, Next},
    response::Redirect,
    routing::{get, post},
};
use chrono::{Duration, Utc};
use limits::wait_response;
use serde::Deserialize;
use subtle::ConstantTimeEq;

type Answer = Result<Response, CheckError>;
impl Identity {
    pub fn router(self, gateway_key: &str) -> Router {
        assert!(gateway_key.len() >= 32);
        let key: Arc<[u8]> = gateway_key.as_bytes().into();
        Arc::new(self)
            .auth_routes()
            .layer(middleware::from_fn_with_state(key, require_gateway))
    }

    pub fn direct_auth_routes(self: Arc<Self>) -> Router {
        self.auth_routes().layer(middleware::from_fn(peer_address))
    }

    fn auth_routes(self: Arc<Self>) -> Router {
        Router::new()
            .route("/api/auth/sign-in/email", post(sign_in))
            .route("/api/auth/get-session", get(get_session))
            .route("/api/auth/sign-out", post(sign_out))
            .route(
                "/api/auth/revoke-other-sessions",
                post(revoke_other_sessions),
            )
            .route("/api/auth/change-password", post(change_password))
            .route("/api/auth/sign-up/email", post(refuse_signup))
            .route("/api/auth/change-email", post(refuse_change))
            .route(
                "/api/auth/error",
                get(|| async { Redirect::to("/?error=authentication_failed") }),
            )
            .merge(email::routes())
            .layer(DefaultBodyLimit::max(65536))
            .layer(middleware::from_fn_with_state(self.clone(), guard))
            .with_state(self)
    }
}
pub(super) fn registration_closed() -> Response {
    error(
        StatusCode::FORBIDDEN,
        "REGISTRATION_CLOSED",
        "Registration is closed. Contact the server operator for an account.",
    )
}

async fn refuse_signup() -> Response {
    error(
        StatusCode::FORBIDDEN,
        "EMAIL_PASSWORD_SIGN_UP_DISABLED",
        "Sign up with the code we email you instead.",
    )
}
async fn refuse_change() -> Response {
    error(
        StatusCode::FORBIDDEN,
        "EMAIL_CHANGE_NEEDS_CODES",
        "Change your email with the codes we send instead.",
    )
}
pub(super) fn browser(h: &HeaderMap) -> bool {
    [
        "cookie",
        "origin",
        "sec-fetch-site",
        "sec-fetch-mode",
        "sec-fetch-dest",
    ]
    .iter()
    .any(|v| h.contains_key(*v))
}
// Do not accept a client-supplied network identity on the direct listener.
async fn peer_address(
    axum::Extension(peer): axum::Extension<std::net::IpAddr>,
    mut req: Request,
    next: Next,
) -> Response {
    req.headers_mut()
        .insert("x-kamille-client-ip", peer.to_string().parse().unwrap());
    next.run(req).await
}

async fn require_gateway(
    State(expected): State<Arc<[u8]>>,
    mut req: Request,
    next: Next,
) -> Answer {
    let key = req
        .headers_mut()
        .remove("x-kamille-auth-key")
        .ok_or(CheckError::Unauthorized)?;
    if !bool::from(expected.as_ref().ct_eq(key.as_bytes())) {
        return Err(CheckError::Unauthorized);
    }
    Ok(next.run(req).await)
}

async fn guard(State(auth): State<Arc<Identity>>, req: Request, next: Next) -> Answer {
    let path = req.uri().path();
    let headers = req.headers();
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if req.method() == Method::POST && browser(headers) {
        if headers
            .get("sec-fetch-site")
            .is_some_and(|v| v == "cross-site")
        {
            return Ok(error(
                StatusCode::FORBIDDEN,
                "CROSS_SITE_SIGN_IN",
                "Sign in on Kamille’s own page.",
            ));
        }
        if !origin.is_some_and(|v| crate::origin::accepts(auth.origin(), v)) {
            return Ok(error(
                StatusCode::FORBIDDEN,
                "MISSING_OR_NULL_ORIGIN",
                "Invalid origin.",
            ));
        }
    }
    if req.method() == Method::HEAD {
        return Ok(StatusCode::METHOD_NOT_ALLOWED.into_response());
    }
    if path != "/api/auth/get-session"
        && let Some(ip) = client_ip(headers)
        && let Some(response) = auth.ip_limit(path, &ip).await?
    {
        return Ok(response);
    }
    if path.starts_with("/api/auth/sign-up/") && !auth.registration_open().await? {
        return Ok(registration_closed());
    }
    let mut response = next.run(req).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("no-referrer"),
    );
    Ok(response)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    email: String,
    password: String,
    remember_me: Option<bool>,
}
fn bad(code: &str, message: &str) -> Response {
    error(StatusCode::BAD_REQUEST, code, message)
}
fn invalid() -> Response {
    error(
        StatusCode::UNAUTHORIZED,
        "INVALID_EMAIL_OR_PASSWORD",
        "Invalid email or password",
    )
}
async fn sign_in(
    State(auth): State<Arc<Identity>>,
    h: HeaderMap,
    body: Result<Json<Login>, axum::extract::rejection::JsonRejection>,
) -> Answer {
    let Ok(Json(input)) = body else {
        return Ok(bad("VALIDATION_ERROR", "Enter an email and password."));
    };
    let email = input.email.to_lowercase();
    if email.len() > 254
        || email.chars().any(|c| c.is_whitespace() || c.is_control())
        || !email.split_once('@').is_some_and(|(n, d)| {
            !n.is_empty() && d.contains('.') && !d.contains('@') && !d.ends_with('.')
        })
    {
        return Ok(bad("INVALID_EMAIL", "Invalid email."));
    }
    if input.password.encode_utf16().count() > 128 {
        return Ok(bad(
            "PASSWORD_TOO_LONG",
            "Use at most 128 characters for your password.",
        ));
    }
    let ip = client_ip(&h);
    let (caller, wait) = auth.sign_in_standing(&email, ip.as_deref()).await?;
    // Neighbours do not use up the site's window for a network that this
    // address already signed in from.
    if matches!(caller, Caller::Stranger)
        && let Some(ip) = ip.as_deref()
        && let Some(response) = auth.site_limit("/api/auth/sign-in/email", ip).await?
    {
        return Ok(response);
    }
    if wait > 0 {
        return Ok(wait_response(wait));
    }
    let mut slot = auth.hash_slot(caller).await?;
    let wait = auth.password_try(&email, ip.as_deref()).await?;
    if wait > 0 {
        return Ok(wait_response(wait));
    }
    let checked = auth.credential(&mut slot, &email, &input.password).await?;
    drop(slot);
    let Some((id, observed)) = checked else {
        return Ok(invalid());
    };
    let mut tx = auth.pool.begin().await?;
    // A concurrent reset or change must win over an old password that
    // finished verification after the new password was saved.
    let owner: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM public."user" WHERE id=$1 AND email=$2 AND disabled_at IS NULL FOR UPDATE"#)
            .bind(&id)
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await?;
    if owner.is_none() || locked_hash(&mut tx, &id).await?.as_ref() != Some(&observed) {
        return Ok(invalid());
    }
    auth.remember(&mut tx, &email, ip.as_deref()).await?;
    let app = !browser(&h);
    let issued = auth
        .issue(&mut tx, &id, &h, app, input.remember_me.unwrap_or(true))
        .await?;
    tx.commit().await?;
    if issued.new_device {
        auth.announce_device(&id, &email, &h, app);
    }
    let body = json!({"redirect":false,"token":issued.token,"user":issued.user});
    Ok(issued.respond(body))
}
pub(super) async fn locked_hash(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
) -> Result<Option<String>, CheckError> {
    let mut rows=sqlx::query_scalar("SELECT password FROM public.account WHERE user_id=$1 AND provider_id='credential' AND password IS NOT NULL LIMIT 2 FOR UPDATE")
        .bind(id).fetch_all(&mut **tx).await?;
    Ok(if rows.len() == 1 { rows.pop() } else { None })
}

async fn get_session(State(auth): State<Arc<Identity>>, headers: HeaderMap) -> Answer {
    let app = headers.contains_key(header::AUTHORIZATION);
    let Some((s, cookies, user)) = auth.session_for_request(&headers, app, true).await? else {
        return Ok(Json(Value::Null).into_response());
    };
    Ok((cookies,Json(json!({"user":user,"session":{"id":s.session_id,"userId":s.user_id,
        "createdAt":s.created_at.and_utc(),"updatedAt":s.updated_at.and_utc(),"expiresAt":s.expires_at.and_utc()}}))).into_response())
}
impl Identity {
    pub async fn session_for_request(
        &self,
        headers: &HeaderMap,
        app: bool,
        profile: bool,
    ) -> Result<Option<(Session, HeaderMap, Value)>, CheckError> {
        let raw = if app {
            self.verifier.app(headers)
        } else {
            self.verifier.web(headers)
        };
        let Some(token) = raw else { return Ok(None) };
        let Some(mut s) = self.lookup(Some(token.clone())).await? else {
            return Ok(None);
        };
        let mut cookies = HeaderMap::new();
        let renew = s.expires_at - s.updated_at > Duration::days(1)
            && s.expires_at <= Utc::now().naive_utc() + Duration::days(6);
        if !profile && !renew {
            return Ok(Some((s, cookies, Value::Null)));
        }
        let mut tx = self.pool.begin().await?;
        if renew {
            let updated:Option<(NaiveDateTime,NaiveDateTime)>=sqlx::query_as("UPDATE public.session SET updated_at=timezone('utc',now()),expires_at=timezone('utc',now())+interval '7 days'
            WHERE id=$1 AND expires_at>timezone('utc',now()) AND expires_at<=timezone('utc',now())+interval '6 days'
            RETURNING updated_at,expires_at").bind(&s.session_id).fetch_optional(&mut *tx).await?;
            if let Some((at, expires)) = updated {
                s.updated_at = at;
                s.expires_at = expires;
                if !app {
                    self.set_cookie(&mut cookies, &self.verifier.sign(&token), Some(604800))?;
                }
            } else {
                let Some((at, expires)) = sqlx::query_as::<_, (NaiveDateTime, NaiveDateTime)>(
                    "SELECT updated_at,expires_at FROM kamille_auth.lookup($1)",
                )
                .bind(token)
                .fetch_optional(&mut *tx)
                .await?
                else {
                    return Ok(None);
                };
                s.updated_at = at;
                s.expires_at = expires;
            }
        }
        if profile && !app {
            self.adopt_device(&mut tx, &s, headers, &mut cookies)
                .await?;
        }
        let user = if profile {
            session::user_json(&mut tx, &s.user_id).await?
        } else {
            Value::Null
        };
        tx.commit().await?;
        Ok(Some((s, cookies, user)))
    }
}

async fn sign_out(State(auth): State<Arc<Identity>>, headers: HeaderMap) -> Answer {
    let app = headers.contains_key(header::AUTHORIZATION);
    let session = if app {
        auth.app_session(&headers).await?
    } else {
        auth.web_session(&headers).await?
    };
    if let Some(s) = session {
        sqlx::query("DELETE FROM public.session WHERE id=$1 AND user_id=$2")
            .bind(s.session_id)
            .bind(s.user_id)
            .execute(&auth.pool)
            .await?;
    }
    let mut cookies = HeaderMap::new();
    if !app {
        auth.set_cookie(&mut cookies, "", Some(0))?;
    }
    Ok((cookies, Json(json!({"success":true}))).into_response())
}
pub(super) async fn lock_current(
    tx: &mut Transaction<'_, Postgres>,
    s: &Session,
) -> Result<String, CheckError> {
    let email = sqlx::query_scalar(r#"SELECT email FROM public."user" WHERE id=$1 FOR UPDATE"#)
        .bind(&s.user_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(CheckError::Unauthorized)?;
    sqlx::query("SELECT 1 FROM public.session WHERE id=$1 AND user_id=$2 AND expires_at>timezone('utc',clock_timestamp()) FOR UPDATE")
        .bind(&s.session_id).bind(&s.user_id).fetch_optional(&mut **tx).await?.ok_or(CheckError::Unauthorized)?;
    Ok(email)
}
async fn revoke_other_sessions(State(auth): State<Arc<Identity>>, headers: HeaderMap) -> Answer {
    let s = auth
        .web_session(&headers)
        .await?
        .ok_or(CheckError::Unauthorized)?;
    let mut tx = auth.pool.begin().await?;
    lock_current(&mut tx, &s).await?;
    sqlx::query("DELETE FROM public.session WHERE user_id=$1 AND id<>$2")
        .bind(&s.user_id)
        .bind(s.session_id)
        .execute(&mut *tx)
        .await?;
    auth.forget_devices(&mut tx, &s.user_id, &headers).await?;
    tx.commit().await?;
    Ok(Json(json!({"status":true})).into_response())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Change {
    current_password: String,
    new_password: String,
}
async fn change_password(
    State(auth): State<Arc<Identity>>,
    headers: HeaderMap,
    Json(input): Json<Change>,
) -> Answer {
    let s = auth
        .web_session(&headers)
        .await?
        .ok_or(CheckError::Unauthorized)?;
    if input.new_password.encode_utf16().count() < 8 {
        return Ok(bad("PASSWORD_TOO_SHORT", "Use at least 8 characters."));
    }
    if input.new_password.encode_utf16().count() > 128
        || input.current_password.encode_utf16().count() > 128
    {
        return Ok(bad("PASSWORD_TOO_LONG", "Use at most 128 characters."));
    }
    let wait = auth.user_wait(&s.user_id).await?;
    if wait > 0 {
        return Ok(wait_response(wait));
    }
    let mut slot = auth.hash_slot(Caller::Known).await?;
    let wait = auth.user_try(&s.user_id).await?;
    if wait > 0 {
        return Ok(wait_response(wait));
    }
    let observed: Option<String> =
        sqlx::query_scalar("SELECT password FROM kamille_auth.passwords WHERE user_id=$1")
            .bind(&s.user_id)
            .fetch_optional(&auth.pool)
            .await?;
    if !slot
        .verify(
            &input.current_password,
            observed.as_deref().unwrap_or_default(),
        )
        .await?
    {
        return Ok(bad("INVALID_PASSWORD", "Incorrect password."));
    }
    let hash = slot.hash(&input.new_password).await?;
    drop(slot);
    let mut tx = auth.pool.begin().await?;
    let email = lock_current(&mut tx, &s).await?;
    if locked_hash(&mut tx, &s.user_id).await? != observed {
        return Err(CheckError::Unauthorized);
    }
    sqlx::query("UPDATE public.account SET password=$1,updated_at=timezone('utc',now()) WHERE user_id=$2 AND provider_id='credential'")
       .bind(hash).bind(&s.user_id).execute(&mut *tx).await?;
    auth.revoke_access(&mut tx, &s.user_id, &email).await?;
    auth.forget_devices(&mut tx, &s.user_id, &headers).await?;
    auth.remember(&mut tx, &email, client_ip(&headers).as_deref())
        .await?;
    let issued = auth
        .issue(&mut tx, &s.user_id, &headers, false, true)
        .await?;
    tx.commit().await?;
    let body = json!({"token":issued.token,"user":issued.user});
    Ok(issued.respond(body))
}

#[cfg(test)]
mod origin_tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    #[tokio::test]
    async fn host_only_cookies_and_browser_origin_checks_use_the_same_policy() {
        const HTTPS: &str = "https://home.example:8443";
        const LOCAL: &str = "http://localhost:8080";
        const IP: &str = "http://127.0.0.1:8080";
        const KEY: &str = "isolated-synthetic-gateway-key-12345";
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        for (canonical, supplied, allowed) in [
            (HTTPS, HTTPS, true),
            (HTTPS, LOCAL, false),
            (HTTPS, "https://kamille.app", false),
            (LOCAL, IP, true),
            (IP, LOCAL, true),
            (LOCAL, "http://localhost:8081", false),
        ] {
            let identity = Identity::with_origin(pool.clone(), &[1; 32], canonical).unwrap();
            let req = Request::post("/api/auth/sign-out")
                .header("x-kamille-auth-key", KEY)
                .header("origin", supplied)
                .header("x-forwarded-host", "untrusted.example")
                .body(Body::empty())
                .unwrap();
            let response = identity.router(KEY).oneshot(req).await.unwrap();
            if !allowed {
                assert_eq!(response.status(), StatusCode::FORBIDDEN);
                assert!(!response.headers().contains_key(header::SET_COOKIE));
                continue;
            }
            assert_eq!(response.status(), StatusCode::OK);
            let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
            assert_eq!(cookie.starts_with("__Secure-"), canonical == HTTPS);
            assert_eq!(cookie.contains("; Secure"), canonical == HTTPS);
            assert!(!cookie.contains("Domain="));
            assert!(cookie.contains("; HttpOnly; SameSite=Lax"));
        }
    }
}
