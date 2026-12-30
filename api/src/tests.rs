use super::*;
use crate::auth::Verifier;
use axum::{Router, body::Body, http::header::AUTHORIZATION, middleware};
use jsonwebtoken::{EncodingKey, Header, encode, get_current_timestamp};
use serde_json::Value;
use tower::ServiceExt;

const KEY: &str = "unit-test-only-01234567890123456789";
const LABELS: &str = "/api/tasks/labels";
const BOOK_CONNECTION: &str = "/api/v1/books/connection";

fn signed(patch: Value) -> String {
    let now = get_current_timestamp();
    let mut claims = json!({"sub":"test-user", "iss":"kamille-web", "aud":"kamille-api", "iat":now, "exp":now+30,"path":LABELS,"method":"GET"});
    for (key, value) in patch.as_object().unwrap() {
        claims[key] = value.clone();
    }
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(KEY.as_bytes()),
    )
    .unwrap();
    format!("Bearer {token}")
}

#[tokio::test]
async fn hardcover_context_is_scoped_to_the_exact_signed_path() {
    // Inspect the middleware output without issuing a provider lookup.
    let probe = Router::new()
        .fallback(|request: Request| async move {
            assert_eq!(
                request
                    .extensions()
                    .get::<book_connection::HardcoverContext>()
                    .is_some(),
                matches!(
                    request.uri().path(),
                    BOOK_CONNECTION | "/api/reading/catalog" | "/api/reading/search"
                )
            );
            StatusCode::OK
        })
        .layer(middleware::from_fn_with_state(
            Verifier::new(KEY).unwrap(),
            auth::require_user,
        ));
    for (path, iss) in [
        (BOOK_CONNECTION, "kamille-mobile"),
        ("/api/reading/catalog", "kamille-web"),
        ("/api/reading/search", "kamille-web"),
        ("/api/v1/books/connection/syncs", "kamille-mobile"),
        ("/api/v1/music/connection", "kamille-mobile"),
        ("/api/settings/notifications", "kamille-web"),
    ] {
        let request = Request::builder()
            .uri(path)
            .header(
                AUTHORIZATION,
                signed(json!({
                    "path":path, "iss":iss, "hardcover":{"configured":false,"catalog":true}
                })),
            )
            .body(Body::empty())
            .unwrap();
        assert_eq!(probe.clone().oneshot(request).await.unwrap().status(), 200);
    }
}

#[test]
fn pause_is_explicit_and_rejects_typos() {
    assert_eq!(writer_paused(Err(env::VarError::NotPresent)), Ok(false));
    assert_eq!(writer_paused(Ok("0".into())), Ok(false));
    assert_eq!(writer_paused(Ok("1".into())), Ok(true));
    assert!(writer_paused(Ok("true".into())).is_err());
}
