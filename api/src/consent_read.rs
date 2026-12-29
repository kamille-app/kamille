//! The web service keeps anonymous lookups, client credentials, session
//! recency, hidden feature copy and the exact redirect URI. Recheck the
//! registered destination and classify the return address for its display.
use crate::{ApiError, User, database::PREPARE};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/oauth/consent", get(consent))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Display {
    client_id: String,
    redirect_digest: String,
    scheme: String,
    host: String,
    scopes: String,
}

pub fn digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn address(scheme: &str, host: &str) -> Option<(String, bool)> {
    if !scheme
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_lowercase)
        || !scheme
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b))
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]_".contains(&b))
    {
        return None;
    }
    match (scheme, host) {
        ("https", "") => None,
        ("https", _) => Some((host.to_owned(), false)),
        (_, "") => Some((format!("{scheme}:"), true)),
        _ => Some((format!("{scheme}://{host}"), true)),
    }
}

async fn consent(
    State(pool): State<PgPool>,
    Extension(_user): Extension<User>,
    Query(d): Query<Display>,
) -> Result<Response, ApiError> {
    let Some((host, device)) = address(&d.scheme, &d.host) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    if !digest(&d.redirect_digest)
        || !matches!(d.scopes.as_str(), "read" | "read write")
        || d.client_id.contains('\0')
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let registered = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM public.kamille_api_consent_returns
          WHERE client_id=$1 AND redirect_digest=$2)",
    )
    .bind(d.client_id)
    .bind(d.redirect_digest)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to verify app registration"))?;
    if !registered {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(json!({
      "redirectHost":host,"returnsToDevice":device,
      "scopes":d.scopes.split(' ').collect::<Vec<_>>()
    }))
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_https_is_a_website() {
        for (scheme, host, label, device) in [
            ("https", "app.test:8443", "app.test:8443", false),
            ("app", "app.test", "app://app.test", true),
            ("app", "", "app:", true),
            ("http", "[::1]:321", "http://[::1]:321", true),
        ] {
            assert_eq!(address(scheme, host), Some((label.to_owned(), device)));
        }
        assert!(address("https", "app.test@other.test").is_none());
    }
}
