use super::*;
use axum::{Json, Router, extract::Path, response::IntoResponse, routing::post};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Instant,
};

/// A local Todoist. The path chooses the answer, which takes some time.
struct Fixture {
    origin: String,
    calls: Arc<AtomicUsize>,
}

impl Fixture {
    async fn start() -> Self {
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let answer = move |Path(kind): Path<String>| {
            let n = seen.fetch_add(1, SeqCst);
            async move {
                sleep(Duration::from_millis(if kind == "slow" {
                    3000
                } else {
                    800
                }))
                .await;
                match kind.as_str() {
                    "refused" => StatusCode::BAD_REQUEST.into_response(),
                    "down" => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                    _ => Json(json!({"access_token":format!("access-{n}"),
                        "refresh_token":format!("refresh-{n}"),"expires_in":3600}))
                    .into_response(),
                }
            }
        };
        let app = Router::new().route("/{kind}", post(answer));
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        Self { origin, calls }
    }
    async fn load(&self, pool: &PgPool, user: &str, kind: &str) -> Result<Token, Error> {
        let provider = Provider {
            http: Client::new(),
            url: format!("{}/{kind}", self.origin),
            id: "fixture".into(),
            secret: "fixture".into(),
        };
        Token::load_from(pool, user, None, || Ok(provider)).await
    }
    fn calls(&self) -> usize {
        self.calls.load(SeqCst)
    }
}

/// The same limits as the writer pool of the API.
async fn pool() -> PgPool {
    let env = |name| std::env::var(name).unwrap();
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_millis(500))
        .connect(&format!(
            "postgres://km_refresh_writer:{}@127.0.0.1:{}/km_refresh",
            env("PROBE_PG_PASSWORD"),
            env("PROBE_PG_PORT")
        ))
        .await
        .unwrap()
}

async fn stored(pool: &PgPool, user: &str) -> Stored {
    Stored::read(pool, user, &Key::load().unwrap(), None)
        .await
        .ok()
        .unwrap()
}

/// What another process does when Todoist sent it a new token.
async fn store_elsewhere(pool: &PgPool, user: &str) {
    let key = Key::load().unwrap();
    let reply = json!({"access_token":"elsewhere","refresh_token":"later","expires_in":3600});
    let (access, save) = rotation(&key, &reply).unwrap();
    let version = stored(pool, user).await.version;
    let saved = Token::store(pool, user, &key, None, &version, &access, &save).await;
    assert_eq!(saved.ok().unwrap().access, "elsewhere");
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_leaves_connections_to_other_writes() {
    let (pool, todoist) = (pool().await, Fixture::start().await);
    let writes = async {
        sleep(Duration::from_millis(300)).await;
        let start = Instant::now();
        let mut slowest = Duration::ZERO;
        while start.elapsed() < Duration::from_secs(2) {
            let write = Instant::now();
            credential(&pool, "other", Uuid::new_v4()).await.unwrap();
            slowest = slowest.max(write.elapsed());
            sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(todoist.calls(), 2);
        slowest
    };
    let (a, b, slowest) = tokio::join!(
        todoist.load(&pool, "slow-a", "slow"),
        todoist.load(&pool, "slow-b", "slow"),
        writes
    );
    assert!(a.is_ok() && b.is_ok());
    assert!(slowest < Duration::from_millis(400), "{slowest:?}");
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_is_shared() {
    let (pool, todoist) = (pool().await, Fixture::start().await);
    let load = || todoist.load(&pool, "shared", "works");
    let (a, b, c) = tokio::join!(load(), load(), load());
    for token in [a, b, c, load().await] {
        assert_eq!(token.ok().unwrap().access, "access-0");
    }
    assert_eq!(todoist.calls(), 1);
    let saved = stored(&pool, "shared").await;
    assert_eq!(saved.refresh(&Key::load().unwrap()).unwrap(), "refresh-0");
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_failure_changes_nothing() {
    let (pool, todoist) = (pool().await, Fixture::start().await);
    let before = stored(&pool, "failed").await.data;
    for (kind, error) in [("down", Unreachable), ("refused", Reconnect)] {
        let answer = todoist.load(&pool, "failed", kind).await;
        assert_eq!(answer.err(), Some(error));
        assert_eq!(stored(&pool, "failed").await.data, before);
    }
    // The next request may try again at once.
    assert!(todoist.load(&pool, "failed", "works").await.is_ok());
    assert_eq!(todoist.calls(), 3);
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_waits_for_another_process() {
    let (pool, todoist) = (pool().await, Fixture::start().await);
    // Another process starts from an empty claim, like this one.
    let old = stored(&pool, "waiting").await;
    let claim = async |held: &mut Claim| claim(&pool, "waiting", held, &old).await.unwrap();
    let mut elsewhere = Claim::default();
    assert!(claim(&mut elsewhere).await);
    assert!(!claim(&mut Claim::default()).await);
    assert!(claim(&mut elsewhere).await);
    let (token, ()) = tokio::join!(todoist.load(&pool, "waiting", "works"), async {
        sleep(Duration::from_millis(600)).await;
        store_elsewhere(&pool, "waiting").await;
    });
    assert_eq!(token.ok().unwrap().access, "elsewhere");
    assert_eq!(todoist.calls(), 0);
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_keeps_a_newer_token() {
    let (pool, todoist) = (pool().await, Fixture::start().await);
    let (token, ()) = tokio::join!(todoist.load(&pool, "overtaken", "works"), async {
        sleep(Duration::from_millis(400)).await;
        store_elsewhere(&pool, "overtaken").await;
    });
    assert_eq!(todoist.calls(), 1);
    assert_eq!(token.ok().unwrap().access, "elsewhere");
    assert_eq!(stored(&pool, "overtaken").await.token.access, "elsewhere");
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_survives_a_caller_that_leaves() {
    let (pool, todoist) = (pool().await, Fixture::start().await);
    let load = || todoist.load(&pool, "left", "works");
    let brief = Duration::from_millis(300);
    assert!(timeout(brief, load()).await.is_err());
    assert_eq!(load().await.ok().unwrap().access, "access-0");
    assert_eq!(todoist.calls(), 1);
}
