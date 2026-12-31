use super::*;
use axum::{
    extract::{MatchedPath, Request},
    http::HeaderValue,
    middleware::Next,
    response::Response,
};

/// Name the route template that a test router matched.
pub(crate) async fn matched_route(request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>().cloned();
    let mut response = next.run(request).await;
    if let Some(route) = route {
        response.headers_mut().insert(
            "x-kamille-route",
            HeaderValue::from_str(route.as_str()).unwrap(),
        );
    }
    response
}

#[test]
fn writer_connections_have_a_default_and_a_range() {
    assert_eq!(writer_connections(Err(env::VarError::NotPresent)), Ok(5));
    assert_eq!(writer_connections(Ok("12".into())), Ok(12));
    for value in ["", "0", "101", "-1", "five"] {
        assert!(writer_connections(Ok(value.into())).is_err());
    }
}

#[test]
fn pause_is_explicit_and_rejects_typos() {
    assert_eq!(writer_paused(Err(env::VarError::NotPresent)), Ok(false));
    assert_eq!(writer_paused(Ok("0".into())), Ok(false));
    assert_eq!(writer_paused(Ok("1".into())), Ok(true));
    assert!(writer_paused(Ok("true".into())).is_err());
}

// The library is not built for tests here, so only the start-up check stops mail.
#[test]
fn a_test_process_cannot_send_mail() {
    assert!(!kamille_api::identity::mail_enabled());
}

#[test]
fn the_html_parser_logs_only_errors() {
    let logged = logged();
    assert!(logged.would_enable("kamille_api::public", &tracing::Level::INFO));
    assert!(logged.would_enable("sqlx::query", &tracing::Level::WARN));
    assert!(!logged.would_enable("html5ever::tree_builder", &tracing::Level::WARN));
    assert!(logged.would_enable("html5ever::tree_builder", &tracing::Level::ERROR));
}
