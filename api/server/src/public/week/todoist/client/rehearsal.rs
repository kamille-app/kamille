use super::*;
use axum::{
    Form, Json, Router,
    extract::Path,
    response::{IntoResponse, Response},
    routing::post,
};
use kamille_api::{jobs::rehearse_refresh, todoist_refresh::Claim};
use std::{
    collections::HashMap,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

/// A local Todoist with the token rules of its public documentation. A refresh
/// replaces the refresh token. Sending the old one again gets the same access
/// token without a refresh token inside the window, and later revokes them all.
#[derive(Clone)]
struct Todoist {
    origin: String,
    state: Arc<Mutex<State>>,
    window: Duration,
}

#[derive(Default)]
struct State {
    calls: usize,
    spent: HashMap<(String, String), (Instant, String)>,
    revoked: Vec<String>,
}

impl Todoist {
    async fn start() -> Self {
        Self::with_window(Duration::from_secs(60)).await
    }
    async fn with_window(window: Duration) -> Self {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let todoist = Self {
            origin: format!("http://{}", socket.local_addr().unwrap()),
            state: Arc::default(),
            window,
        };
        let server = todoist.clone();
        // The path names the account, and the answer or its delay.
        let app = Router::new().route(
            "/{user}/{kind}/oauth/access_token",
            post(
                move |Path((user, kind)): Path<(String, String)>,
                      Form(form): Form<HashMap<String, String>>| {
                    let answer = server.answer(user, &kind, form["refresh_token"].clone());
                    async move {
                        sleep(Duration::from_millis(kind.parse().unwrap_or(300))).await;
                        answer
                    }
                },
            ),
        );
        tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        todoist
    }
    fn answer(&self, user: String, kind: &str, refresh: String) -> Response {
        let mut state = self.state.lock().unwrap();
        let n = state.calls;
        state.calls += 1;
        let refused = || {
            let body = Json(json!({"error":"invalid_grant"}));
            (StatusCode::BAD_REQUEST, body).into_response()
        };
        if kind == "down" {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        if kind == "refused" || state.revoked.contains(&user) {
            return refused();
        }
        if let Some((at, access)) = state.spent.get(&(user.clone(), refresh.clone())) {
            if at.elapsed() < self.window {
                return Json(
                    json!({"access_token":access,"token_type":"Bearer","expires_in":3600}),
                )
                .into_response();
            }
            state.revoked.push(user);
            return refused();
        }
        let access = format!("access-{n}");
        state
            .spent
            .insert((user, refresh), (Instant::now(), access.clone()));
        Json(
            json!({"access_token":access,"token_type":"Bearer","expires_in":3600,
            "refresh_token":format!("refresh-{n}")}),
        )
        .into_response()
    }
    fn calls(&self) -> usize {
        self.state.lock().unwrap().calls
    }
    async fn called(&self, times: usize) {
        let calls = async {
            while self.calls() < times {
                sleep(Duration::from_millis(10)).await;
            }
        };
        timeout(Duration::from_secs(10), calls).await.unwrap();
    }
    fn account(&self, user: &str, kind: &str) -> String {
        format!("{}/{user}/{kind}", self.origin)
    }
    async fn load(&self, pool: &PgPool, user: &str, kind: &str) -> Result<Token, Error> {
        request(pool, user, &self.account(user, kind)).await
    }
    async fn job(&self, claims: bool, user: &str, kind: &str) -> Result<String, ()> {
        job(claims, user, self.account(user, kind)).await
    }
    /// Run the same in another process, which starts before anything else here.
    async fn elsewhere(
        &self,
        what: &str,
        user: &str,
        kind: &str,
    ) -> tokio::task::JoinHandle<String> {
        let started = self.calls() + 1;
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--nocapture", "--exact"])
            .arg("public::week::todoist::client::rehearsal::another_process")
            .env("PROBE_ANOTHER", what)
            .env("PROBE_USER", user)
            .env("PROBE_ORIGIN", self.account(user, kind))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        self.called(started).await;
        tokio::task::spawn_blocking(move || {
            let output = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
            let (_, answer) = output.split_once("ANSWER ").expect("no answer");
            answer.lines().next().unwrap().to_owned()
        })
    }
}

async fn request(pool: &PgPool, user: &str, origin: &str) -> Result<Token, Error> {
    let provider = Provider {
        http: Client::new(),
        url: format!("{origin}/oauth/access_token"),
        id: "fixture".into(),
        secret: "fixture".into(),
    };
    Token::load_from(pool, user, None, || Ok(provider)).await
}

async fn job(claims: bool, user: &str, origin: String) -> Result<String, ()> {
    let writer = if claims { Some(pool().await) } else { None };
    rehearse_refresh(&pool_as("km_test_worker").await, writer, user, origin).await
}

/// Small and impatient, like the writer pool of the API.
async fn pool() -> PgPool {
    pool_as("km_refresh_writer").await
}
async fn pool_as(login: &str) -> PgPool {
    let env = |name| std::env::var(name).unwrap();
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_millis(500))
        .connect(&format!(
            "postgres://{login}:{}@127.0.0.1:{}/km_refresh",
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
async fn tokens(pool: &PgPool, user: &str) -> (String, String) {
    let stored = stored(pool, user).await;
    let refresh = stored.refresh(&Key::load().unwrap()).unwrap();
    (stored.token.access, refresh)
}
fn pair(access: &str, refresh: &str) -> (String, String) {
    (access.to_owned(), refresh.to_owned())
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

/// Not a test of its own. `elsewhere` starts it as a second process.
#[tokio::test]
#[ignore = "started by the other tests"]
async fn another_process() {
    let Ok(what) = std::env::var("PROBE_ANOTHER") else {
        return;
    };
    let env = |name| std::env::var(name).unwrap();
    let (user, origin) = (env("PROBE_USER"), env("PROBE_ORIGIN"));
    let answer = match what.as_str() {
        "request" => request(&pool().await, &user, &origin)
            .await
            .map(|token| token.access)
            .map_err(|error| format!("{error:?}")),
        what => job(what == "job", &user, origin)
            .await
            .map_err(|()| "failed".to_owned()),
    };
    println!("\nANSWER {}", answer.unwrap_or_else(|error| error));
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_leaves_connections_to_other_writes() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    let writes = async {
        todoist.called(2).await;
        let start = Instant::now();
        let mut slowest = Duration::ZERO;
        while start.elapsed() < Duration::from_secs(2) {
            let write = Instant::now();
            credential(&pool, "other", Uuid::new_v4()).await.unwrap();
            slowest = slowest.max(write.elapsed());
            sleep(Duration::from_millis(20)).await;
        }
        slowest
    };
    let (a, b, slowest) = tokio::join!(
        todoist.load(&pool, "slow-a", "3000"),
        todoist.load(&pool, "slow-b", "3000"),
        writes
    );
    assert!(a.is_ok() && b.is_ok());
    assert!(slowest < Duration::from_millis(400), "{slowest:?}");
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_is_shared() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    let load = || todoist.load(&pool, "shared", "800");
    // The job takes the same turns, even without a claim.
    let (a, b, c, job) = tokio::join!(load(), load(), load(), todoist.job(false, "shared", "800"));
    for token in [a, b, c, load().await] {
        assert_eq!(token.ok().unwrap().access, "access-0");
    }
    assert_eq!(job.unwrap(), "access-0");
    assert_eq!(todoist.calls(), 1);
    assert_eq!(tokens(&pool, "shared").await, pair("access-0", "refresh-0"));
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_failure_changes_nothing() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    let before = stored(&pool, "failed").await.data;
    for (kind, error) in [("down", Unreachable), ("refused", Reconnect)] {
        let answer = todoist.load(&pool, "failed", kind).await;
        assert_eq!(answer.err(), Some(error));
        assert_eq!(stored(&pool, "failed").await.data, before);
    }
    // The next request may try again at once.
    assert!(todoist.load(&pool, "failed", "300").await.is_ok());
    assert_eq!(todoist.calls(), 3);
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_waits_for_a_claim() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    let old = stored(&pool, "waiting").await;
    let claim = async |held: &mut Claim| {
        claim(&pool, "waiting", held, old.token.id, &old.version)
            .await
            .unwrap()
    };
    // Every process starts from an empty claim.
    let mut elsewhere = Claim::default();
    assert!(claim(&mut elsewhere).await);
    assert!(!claim(&mut Claim::default()).await);
    assert!(claim(&mut elsewhere).await);
    let (token, job, ()) = tokio::join!(
        todoist.load(&pool, "waiting", "300"),
        todoist.job(true, "waiting", "300"),
        async {
            sleep(Duration::from_millis(600)).await;
            store_elsewhere(&pool, "waiting").await;
        }
    );
    assert_eq!(token.ok().unwrap().access, "elsewhere");
    assert_eq!(job.unwrap(), "elsewhere");
    assert_eq!(todoist.calls(), 0);
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_is_claimed_across_processes() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    for (n, (first, second)) in [
        ("job", "request"),
        ("request", "job"),
        ("request", "request"),
    ]
    .into_iter()
    .enumerate()
    {
        let user = format!("claimed-{}", n + 1);
        let other = todoist.elsewhere(first, &user, "1000").await;
        let own = match second {
            "job" => todoist.job(true, &user, "10").await.unwrap(),
            _ => todoist.load(&pool, &user, "10").await.ok().unwrap().access,
        };
        let access = format!("access-{n}");
        assert_eq!(
            (own, other.await.unwrap()),
            (access.clone(), access.clone())
        );
        assert_eq!(todoist.calls(), n + 1, "{first} and {second}");
        let expected = pair(&access, &format!("refresh-{n}"));
        assert_eq!(tokens(&pool, &user).await, expected);
    }
}

// Without a claim both send the same refresh token. The first one gets the next
// refresh token, but its answer arrives last.
#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_keeps_the_only_new_refresh_token() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    let other = todoist
        .elsewhere("job without claims", "unclaimed-1", "1500")
        .await;
    let own = todoist.load(&pool, "unclaimed-1", "10").await;
    assert_eq!(own.ok().unwrap().access, "access-0");
    assert_eq!(other.await.unwrap(), "access-0");
    assert_eq!(todoist.calls(), 2);
    let expected = pair("access-0", "refresh-0");
    assert_eq!(tokens(&pool, "unclaimed-1").await, expected);

    let other = todoist.elsewhere("request", "unclaimed-2", "1500").await;
    let own = todoist.job(false, "unclaimed-2", "10").await;
    assert_eq!(own.unwrap(), "access-2");
    assert_eq!(other.await.unwrap(), "access-2");
    assert_eq!(todoist.calls(), 4);
    let expected = pair("access-2", "refresh-2");
    assert_eq!(tokens(&pool, "unclaimed-2").await, expected);
}

// An earlier version saves the repeated access token beside the old refresh token.
#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_replaces_an_unchanged_refresh_token() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    for (n, user) in ["moved-1", "moved-2"].into_iter().enumerate() {
        let moved = async {
            todoist.called(n + 1).await;
            let old = stored(&pool, user).await;
            let (access, iv) = Key::load().unwrap().seal("repeated").unwrap();
            let save = json!({"access":access,"iv":iv,"refresh":old.data["refresh"],
                "nonce":old.data["nonce"],"expiry":3600,"type":"Bearer","scope":""});
            let saved: bool =
                sqlx::query_scalar("SELECT public.kamille_api_todoist_refresh($1,$2,$3,$4)")
                    .bind(user)
                    .bind(Uuid::new_v4())
                    .bind(old.token.id)
                    .bind(save)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert!(saved);
        };
        let refresh = async {
            match n {
                0 => todoist.load(&pool, user, "800").await.ok().unwrap().access,
                _ => todoist.job(true, user, "800").await.unwrap(),
            }
        };
        let access = format!("access-{n}");
        assert_eq!(tokio::join!(refresh, moved).0, access);
        let expected = pair(&access, &format!("refresh-{n}"));
        assert_eq!(tokens(&pool, user).await, expected);
    }
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_keeps_a_newer_token() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    let (token, ()) = tokio::join!(todoist.load(&pool, "overtaken", "800"), async {
        todoist.called(1).await;
        store_elsewhere(&pool, "overtaken").await;
    });
    assert_eq!(token.ok().unwrap().access, "elsewhere");
    let expected = pair("elsewhere", "later");
    assert_eq!(tokens(&pool, "overtaken").await, expected);
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_refusal_yields_to_a_newer_token() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    for (n, user) in ["newer-1", "newer-2"].into_iter().enumerate() {
        let refresh = async {
            match n {
                0 => {
                    todoist
                        .load(&pool, user, "refused")
                        .await
                        .ok()
                        .unwrap()
                        .access
                }
                _ => todoist.job(true, user, "refused").await.unwrap(),
            }
        };
        let newer = async {
            todoist.called(n + 1).await;
            // The refusal takes 300 ms.
            sleep(Duration::from_millis(450)).await;
            store_elsewhere(&pool, user).await;
        };
        assert_eq!(tokio::join!(refresh, newer).0, "elsewhere");
    }
}

// The process that received the new refresh token died before it saved it.
#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_never_saves_the_old_refresh_token_again() {
    let (pool, todoist) = (
        pool().await,
        Todoist::with_window(Duration::from_secs(2)).await,
    );
    for user in ["crashed-1", "crashed-2"] {
        let (_, refresh) = tokens(&pool, user).await;
        let url = format!("{}/oauth/access_token", todoist.account(user, "10"));
        let sent = Client::new().post(url).form(&[("refresh_token", refresh)]);
        assert!(sent.send().await.unwrap().status().is_success());
    }
    let before = tokens(&pool, "crashed-1").await;
    let (token, job) = tokio::join!(
        todoist.load(&pool, "crashed-1", "10"),
        todoist.job(true, "crashed-2", "10")
    );
    assert_eq!((token.err(), job), (Some(Unreachable), Err(())));
    for user in ["crashed-1", "crashed-2"] {
        assert_eq!(tokens(&pool, user).await, before);
        assert!(!stored(&pool, user).await.valid);
    }
    // Later Todoist revokes the connection, and only then it has to be renewed.
    let (token, job) = tokio::join!(
        todoist.load(&pool, "crashed-1", "10"),
        todoist.job(true, "crashed-2", "10")
    );
    assert_eq!((token.err(), job), (Some(Reconnect), Err(())));
    let worker = pool_as("km_test_worker").await;
    let run: Option<Value> =
        sqlx::query_scalar("SELECT public.kamille_worker_todoist('crashed-2','start',$1)")
            .bind(json!({"trigger":"push"}))
            .fetch_one(&worker)
            .await
            .unwrap();
    assert_eq!(run, None, "the job did not ask for a new connection");
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_survives_a_busy_database() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    let busy = async {
        todoist.called(1).await;
        let held = (pool.acquire().await.unwrap(), pool.acquire().await.unwrap());
        sleep(Duration::from_secs(2)).await;
        drop(held);
    };
    let (token, ()) = tokio::join!(todoist.load(&pool, "busy", "300"), busy);
    assert_eq!(token.ok().unwrap().access, "access-0");
    assert_eq!(tokens(&pool, "busy").await, pair("access-0", "refresh-0"));
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_logs_a_token_it_could_not_save() {
    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let (log, todoist) = (Log::default(), Todoist::start().await);
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let (closed, open) = (pool().await, pool().await);
    let (token, ()) = tokio::join!(todoist.load(&closed, "closed-1", "300"), async {
        todoist.called(1).await;
        closed.close().await;
    });
    assert_eq!(token.err(), Some(Unreachable));
    let worker = pool_as("km_test_worker").await;
    let origin = todoist.account("closed-2", "300");
    let job = rehearse_refresh(&worker, Some(open.clone()), "closed-2", origin);
    let (token, ()) = tokio::join!(job, async {
        todoist.called(2).await;
        worker.close().await;
    });
    assert_eq!(token, Err(()));
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert_eq!(log.matches("it could not be saved").count(), 2, "{log}");
    assert!(
        !log.contains("access-") && !log.contains("refresh-"),
        "{log}"
    );
    for user in ["closed-1", "closed-2"] {
        assert!(!stored(&open, user).await.valid);
    }
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_survives_a_caller_that_leaves() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    let load = || todoist.load(&pool, "left", "800");
    let brief = Duration::from_millis(300);
    assert!(timeout(brief, load()).await.is_err());
    assert_eq!(load().await.ok().unwrap().access, "access-0");
    assert_eq!(todoist.calls(), 1);
}
