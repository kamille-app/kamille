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

/// A database that answers each login after `delay`, and then hangs up.
async fn slow_database(delay: Duration, answer: &'static [u8]) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut login = [0; 1024];
                let _ = socket.read(&mut login).await;
                tokio::time::sleep(delay).await;
                let _ = socket.write_all(answer).await;
                let _ = socket.read(&mut login).await;
            });
        }
    });
    format!("postgresql://writer:secret@127.0.0.1:{port}/kamille?sslmode=disable")
}

#[tokio::test]
async fn a_start_waits_for_a_slow_writer_login() {
    // Signed in, then ready for a query.
    let url = slow_database(
        Duration::from_millis(1200),
        b"R\0\0\0\x08\0\0\0\0Z\0\0\0\x05I",
    )
    .await;
    // The next step, which this database does not answer.
    assert_eq!(
        writer_pool(&url, 5).await.err(),
        Some("unsafe writer permissions or unavailable schema")
    );
}

#[tokio::test]
async fn a_start_does_not_wait_for_a_refused_writer_login() {
    let url = slow_database(Duration::ZERO, b"E\0\0\0\x1cSFATAL\0C28P01\0Mrefused\0\0").await;
    let start = std::time::Instant::now();
    assert_eq!(writer_pool(&url, 5).await.err(), Some("writer unavailable"));
    assert!(start.elapsed() < WRITER_START);
}
