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

const UNSAFE: Option<&str> = Some("unsafe writer permissions or unavailable schema");
const UNAVAILABLE: Option<&str> = Some("writer unavailable");

/// What a stand-in for PostgreSQL does with one connection.
#[derive(Clone, Copy)]
enum Turn {
    HangsUp,
    RefusesLogin(&'static str),
    RefusesCheck(&'static str),
    /// The login works, and the check of its permissions says this.
    Says(bool),
}

const READY: &str = "Z\0\0\0\x05I";

fn refusal(code: &str) -> String {
    format!("E\0\0\0\x1cSERROR\0C{code}\0Mrefused\0\0{READY}")
}

/// Read a query until the message that asks for its answer.
async fn asked(socket: &mut tokio::net::TcpStream) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    const SYNC: &[u8] = b"S\0\0\0\x04";
    let mut query = vec![];
    while socket.read_buf(&mut query).await.is_ok_and(|read| read > 0) {
        if query == SYNC {
            // A pool only asks whether the connection still works.
            let _ = socket.write_all(READY.as_bytes()).await;
            query.clear();
        } else if query.ends_with(SYNC) {
            return;
        }
    }
}

async fn take_turn(mut socket: tokio::net::TcpStream, delay: Duration, turn: Turn) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut login = [0; 1024];
    // The question about TLS comes first.
    socket.read_exact(&mut login[..8]).await.unwrap();
    if matches!(turn, Turn::HangsUp) {
        return;
    }
    socket.write_all(b"N").await.unwrap();
    let _ = socket.read(&mut login).await;
    tokio::time::sleep(delay).await;
    if let Turn::RefusesLogin(code) = turn {
        let _ = socket.write_all(refusal(code).as_bytes()).await;
        return;
    }
    let signed_in = format!("R\0\0\0\x08\0\0\0\0{READY}");
    let _ = socket.write_all(signed_in.as_bytes()).await;
    asked(&mut socket).await;
    let answers = match turn {
        Turn::Says(safe) => [
            // One parameter and one column, both boolean.
            format!(
                "1\0\0\0\x04t\0\0\0\x0a\0\x01\0\0\0\x10\
                 T\0\0\0\x1b\0\x01ok\0\0\0\0\0\0\0\0\0\0\x10\0\x01\0\0\0\0\0\0{READY}"
            ),
            format!(
                "2\0\0\0\x04D\0\0\0\x0b\0\x01\0\0\0\x01{}C\0\0\0\x0dSELECT 1\0{READY}",
                char::from(u8::from(safe))
            ),
        ],
        Turn::RefusesCheck(code) => [refusal(code), String::new()],
        _ => unreachable!(),
    };
    for answer in answers {
        let _ = socket.write_all(answer.as_bytes()).await;
        asked(&mut socket).await;
    }
}

/// How a start ends, after how long and after how many tries. Each connection
/// takes the next turn, and the last turn repeats.
async fn start_with(
    up_after: Duration,
    delay: Duration,
    turns: &'static [Turn],
) -> (Option<&'static str>, Duration, usize) {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_reuseaddr(true).unwrap();
    // Taken, but it refuses connections until it listens.
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = socket.local_addr().unwrap().port();
    let tries = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let taken = tries.clone();
    tokio::spawn(async move {
        tokio::time::sleep(up_after).await;
        let listener = socket.listen(8).unwrap();
        while let Ok((socket, _)) = listener.accept().await {
            let n = taken.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            tokio::spawn(take_turn(socket, delay, turns[n.min(turns.len() - 1)]));
        }
    });
    let url = format!("postgresql://writer:secret@127.0.0.1:{port}/kamille?sslmode=prefer");
    let start = std::time::Instant::now();
    let end = writer_pool(&url, 5).await.err();
    let tries = tries.load(std::sync::atomic::Ordering::Relaxed);
    (end, start.elapsed(), tries)
}

const AT_ONCE: Duration = Duration::ZERO;

#[tokio::test]
async fn a_start_waits_for_a_slow_writer_login() {
    let slow = Duration::from_millis(3500);
    let (end, _, tries) = start_with(AT_ONCE, slow, &[Turn::Says(true)]).await;
    assert_eq!((end, tries), (None, 1));
}

#[tokio::test]
async fn a_start_waits_for_a_database_that_is_not_up_yet() {
    let late = Duration::from_millis(2500);
    let (end, waited, _) = start_with(late, AT_ONCE, &[Turn::Says(true)]).await;
    assert_eq!(end, None);
    assert!(waited >= late);
}

#[tokio::test]
async fn a_start_gives_up_on_a_database_that_never_answers() {
    let never = Duration::from_secs(60);
    let (end, waited, _) = start_with(AT_ONCE, never, &[Turn::Says(true)]).await;
    assert_eq!(end, UNAVAILABLE);
    assert!(waited > database::START / 2 && waited < database::START * 2);
}

#[tokio::test]
async fn a_start_waits_for_a_check_behind_a_lock() {
    let turns = &[Turn::RefusesCheck("57014"), Turn::Says(true)];
    let (end, _, tries) = start_with(AT_ONCE, AT_ONCE, turns).await;
    assert_eq!((end, tries), (None, 2));
}

#[tokio::test]
async fn a_start_waits_for_a_proxy_that_hangs_up() {
    let turns = &[Turn::HangsUp, Turn::Says(true)];
    let (end, _, tries) = start_with(AT_ONCE, AT_ONCE, turns).await;
    assert_eq!((end, tries), (None, 2));
}

/// The second try would work, so these must not get one.
#[tokio::test]
async fn a_start_ends_at_once_after_a_final_answer() {
    for (turns, expected) in [
        (&[Turn::Says(false), Turn::Says(true)], UNSAFE),
        (&[Turn::RefusesCheck("42883"), Turn::Says(true)], UNSAFE),
        (
            &[Turn::RefusesLogin("28P01"), Turn::Says(true)],
            UNAVAILABLE,
        ),
    ] {
        let (end, _, tries) = start_with(AT_ONCE, AT_ONCE, turns).await;
        assert_eq!((end, tries), (expected, 1));
    }
}
