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

/// What a finished check of the writer's permissions says here.
const CHECKED: Option<&str> = Some("unsafe writer permissions or unavailable schema");
const SIGNED_IN: &str = "R\0\0\0\x08\0\0\0\0Z\0\0\0\x05I";

fn refusal(code: &str) -> String {
    format!("E\0\0\0\x1cSERROR\0C{code}\0Mrefused\0\0Z\0\0\0\x05I")
}

fn writer_url(port: u16) -> String {
    format!("postgresql://writer:secret@127.0.0.1:{port}/kamille?sslmode=disable")
}

/// A stand-in for PostgreSQL. It answers each login after `delay`, and then
/// refuses the check with the SQLSTATE `check`.
async fn serve(listener: TcpListener, delay: Duration, login: String, check: &'static str) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    while let Ok((mut socket, _)) = listener.accept().await {
        let login = login.clone();
        tokio::spawn(async move {
            let mut asked = [0; 65536];
            let _ = socket.read(&mut asked).await;
            tokio::time::sleep(delay).await;
            let _ = socket.write_all(login.as_bytes()).await;
            let _ = socket.read(&mut asked).await;
            let _ = socket.write_all(refusal(check).as_bytes()).await;
            while socket.read(&mut asked).await.is_ok_and(|read| read > 0) {}
        });
    }
}

/// How a start with this stand-in ends, and after how long.
async fn start_with(
    delay: Duration,
    login: String,
    check: &'static str,
) -> (Option<&'static str>, Duration) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = writer_url(listener.local_addr().unwrap().port());
    tokio::spawn(serve(listener, delay, login, check));
    let start = std::time::Instant::now();
    (writer_pool(&url, 5).await.err(), start.elapsed())
}

#[tokio::test]
async fn a_start_waits_for_a_slow_writer_login() {
    let delay = Duration::from_millis(3500);
    let (end, _) = start_with(delay, SIGNED_IN.into(), "42883").await;
    assert_eq!(end, CHECKED);
}

#[tokio::test]
async fn a_start_waits_for_a_database_that_is_not_up_yet() {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_reuseaddr(true).unwrap();
    // Taken, but it refuses connections until it listens.
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let url = writer_url(socket.local_addr().unwrap().port());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let listener = socket.listen(8).unwrap();
        serve(listener, Duration::ZERO, SIGNED_IN.into(), "42883").await;
    });
    assert_eq!(writer_pool(&url, 5).await.err(), CHECKED);
}

#[tokio::test]
async fn a_start_gives_up_on_a_database_that_never_answers() {
    let (end, waited) = start_with(Duration::from_secs(60), SIGNED_IN.into(), "42883").await;
    assert_eq!(end, Some("writer unavailable"));
    assert!(waited > database::START / 2 && waited < database::START * 2);
}

#[tokio::test]
async fn a_start_tries_a_check_again_that_ran_out_of_time() {
    let (end, waited) = start_with(Duration::ZERO, SIGNED_IN.into(), "57014").await;
    assert_eq!(end, Some("writer unavailable"));
    assert!(waited > database::START / 2);
}

#[tokio::test]
async fn a_start_does_not_wait_for_a_refused_writer_login() {
    let (end, waited) = start_with(Duration::ZERO, refusal("28P01"), "42883").await;
    assert_eq!(end, Some("writer unavailable"));
    assert!(waited < database::START / 2);
}
