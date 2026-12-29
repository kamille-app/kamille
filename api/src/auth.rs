//! Only the web service can assert the result of its Better Auth lookup.
//! This listener does not accept browser sessions or mobile access tokens.
use crate::{
    book_connection::HardcoverContext, deletion_status::DeletionContext,
    device_reads::DeviceContext, screen_titles::FoundTitles,
};
use axum::{
    extract::{Request, State},
    http::{Method, StatusCode, header::AUTHORIZATION},
    middleware::Next,
    response::Response,
};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, get_current_timestamp};
use serde::Deserialize;

#[derive(Clone)]
pub struct User {
    pub id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Claims {
    sub: String,
    iss: String,
    method: String,
    path: String,
    iat: u64,
    exp: u64,
    device_key: Option<String>,
    push_available: Option<bool>,
    deletion: Option<DeletionContext>,
    hardcover: Option<HardcoverContext>,
    titles: Option<FoundTitles>,
}

#[derive(Clone)]
pub struct Verifier {
    key: DecodingKey,
    validation: Validation,
}

impl Verifier {
    pub fn new(secret: &str) -> Result<Self, &'static str> {
        if secret.trim().len() < 32 {
            return Err("KAMILLE_API_SECRET must contain at least 32 bytes");
        }
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_audience(&["kamille-api"]);
        validation.set_issuer(&["kamille-web", "kamille-mobile"]);
        validation.set_required_spec_claims(&["aud", "iss", "sub", "exp"]);
        validation.leeway = 0;
        validation.validate_nbf = true;
        Ok(Self {
            key: DecodingKey::from_secret(secret.as_bytes()),
            validation,
        })
    }

    fn identify(&self, request: &Request) -> Option<Claims> {
        if request.method() != Method::GET {
            return None;
        }
        let mut headers = request.headers().get_all(AUTHORIZATION).iter();
        let token = headers.next()?.to_str().ok()?.strip_prefix("Bearer ")?;
        if headers.next().is_some() || token.len() > 4096 {
            return None;
        }
        let claims = decode::<Claims>(token, &self.key, &self.validation)
            .ok()?
            .claims;
        let now = get_current_timestamp();
        let expected_issuer = if request.uri().path().starts_with("/api/v1/") {
            "kamille-mobile"
        } else {
            "kamille-web"
        };
        if claims.iss != expected_issuer
            || claims.sub.trim().is_empty()
            || claims.path != request.uri().path()
            || claims.method != request.method().as_str()
            || claims.iat > now + 3
            || claims.exp <= now
            || !(1..=30).contains(&claims.exp.saturating_sub(claims.iat))
        {
            return None;
        }
        Some(claims)
    }
}

pub async fn require_user(
    State(verifier): State<Verifier>,
    mut request: Request,
    next: Next,
) -> Result<Response, (StatusCode, &'static str)> {
    let claims = verifier
        .identify(&request)
        .ok_or((StatusCode::UNAUTHORIZED, "Unauthorized"))?;
    request.headers_mut().remove(AUTHORIZATION);
    if claims.path == "/api/v1/push/device"
        && let (Some(key), Some(available)) = (claims.device_key, claims.push_available)
    {
        request
            .extensions_mut()
            .insert(DeviceContext { key, available });
    }
    if matches!(
        claims.path.as_str(),
        "/api/account/delete" | "/api/v1/settings/account-deletion"
    ) && let Some(context) = claims.deletion
    {
        request.extensions_mut().insert(context);
    }
    if matches!(
        claims.path.as_str(),
        "/api/v1/books/connection"
            | "/api/v1/books/search"
            | "/api/reading/catalog"
            | "/api/reading/search"
    ) && let Some(context) = claims.hardcover
    {
        request.extensions_mut().insert(context);
    }
    if claims.path == "/api/v1/watching/search"
        && let Some(found) = claims.titles
    {
        request.extensions_mut().insert(found);
    }
    request.extensions_mut().insert(User { id: claims.sub });
    Ok(next.run(request).await)
}
