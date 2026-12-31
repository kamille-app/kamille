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
/// A test decides when an answer leaves and when the window ends, so that no
/// step depends on how fast the computer is.
#[derive(Clone)]
struct Todoist {
    origin: String,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    calls: usize,
    held: Vec<String>,
    spent: HashMap<(String, String), String>,
    window_over: bool,
    revoked: Vec<String>,
}

impl Todoist {
    async fn start() -> Self {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let todoist = Self {
            origin: format!("http://{}", socket.local_addr().unwrap()),
            state: Arc::default(),
        };
        let server = todoist.clone();
        // The path names the account and the answer.
        let app = Router::new().route(
            "/{user}/{kind}/oauth/access_token",
            post(
                move |Path((user, kind)): Path<(String, String)>,
                      Form(form): Form<HashMap<String, String>>| {
                    let answer = server.answer(&user, &kind, form["refresh_token"].clone());
                    let server = server.clone();
                    async move {
                        while server.state.lock().unwrap().held.contains(&user) {
                            sleep(LOOK).await;
                        }
                        answer
                    }
                },
            ),
        );
        tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        todoist
    }
    fn answer(&self, user: &str, kind: &str, refresh: String) -> Response {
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
        if kind == "refused" || state.revoked.iter().any(|u| u == user) {
            return refused();
        }
        if let Some(access) = state.spent.get(&(user.to_owned(), refresh.clone())) {
            if !state.window_over {
                return Json(
                    json!({"access_token":access,"token_type":"Bearer","expires_in":3600}),
                )
                .into_response();
            }
            state.revoked.push(user.to_owned());
            return refused();
        }
        let access = format!("access-{n}");
        state
            .spent
            .insert((user.to_owned(), refresh), access.clone());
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
        soon(async || (self.calls() >= times).then_some(())).await;
    }
    /// Keep the answers for this account until `release`.
    fn hold(&self, user: &str) {
        self.state.lock().unwrap().held.push(user.to_owned());
    }
    fn release(&self, user: &str) {
        self.state.lock().unwrap().held.retain(|held| held != user);
    }
    fn end_window(&self) {
        self.state.lock().unwrap().window_over = true;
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

const LOOK: Duration = Duration::from_millis(10);

/// What another task or process brings about. The limit only ends a test in
/// which that never happens.
async fn soon<T>(mut look: impl AsyncFnMut() -> Option<T>) -> T {
    let found = async {
        loop {
            if let Some(found) = look().await {
                return found;
            }
            sleep(LOOK).await;
        }
    };
    timeout(Duration::from_secs(60), found).await.unwrap()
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

/// Small, like the writer pool of the API.
async fn pool() -> PgPool {
    pool_as("km_refresh_writer").await
}
async fn pool_as(login: &str) -> PgPool {
    pool_with(login, Duration::from_secs(10)).await
}
async fn pool_with(login: &str, patience: Duration) -> PgPool {
    let env = |name| std::env::var(name).unwrap();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(patience)
        .connect_lazy(&format!(
            "postgres://{login}:{}@127.0.0.1:{}/km_refresh",
            env("PROBE_PG_PASSWORD"),
            env("PROBE_PG_PORT")
        ))
        .unwrap();
    // Connect now. A slow computer needs much of a limit only for that.
    drop(every_connection(&pool).await);
    pool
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

/// The same while a process looks for a newer token after the refusal that this
/// releases. The look waits for this change, so it cannot come too late.
async fn store_during_a_look(todoist: &Todoist, user: &str) {
    let (pool, key) = (pool().await, Key::load().unwrap());
    let reply = json!({"access_token":"elsewhere","refresh_token":"later","expires_in":3600});
    let (_, save) = rotation(&key, &reply).unwrap();
    let mut tx = pool.begin().await.unwrap();
    // This read locks the credential until the commit.
    let old = Stored::read(&mut *tx, user, &key, None).await.ok().unwrap();
    let refused = Instant::now();
    todoist.release(user);
    soon(async || {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM pg_locks WHERE NOT granted AND locktype='transactionid'
              AND transactionid=pg_current_xact_id()::xid)",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        waiting.then_some(())
    })
    .await;
    // Whoever looked only at once would miss what is saved until now.
    assert!(refused.elapsed() >= POLL);
    let saved: bool = sqlx::query_scalar("SELECT public.kamille_api_todoist_refresh($1,$2,$3,$4)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(old.token.id)
        .bind(save)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(saved);
    tx.commit().await.unwrap();
}

/// Both connections of a pool. It has no more, so nobody else holds one.
async fn every_connection(pool: &PgPool) -> [sqlx::pool::PoolConnection<sqlx::Postgres>; 2] {
    let one = async || pool.acquire().await.ok();
    [soon(one).await, soon(one).await]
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
    todoist.hold("slow-a");
    todoist.hold("slow-b");
    let write = async {
        todoist.called(2).await;
        // Todoist answers neither before this is done.
        let [mut one, two] = every_connection(&pool).await;
        credential(&mut *one, "other", Uuid::new_v4())
            .await
            .unwrap();
        drop((one, two));
        todoist.release("slow-a");
        todoist.release("slow-b");
    };
    let (a, b, ()) = tokio::join!(
        todoist.load(&pool, "slow-a", "new"),
        todoist.load(&pool, "slow-b", "new"),
        write
    );
    assert!(a.is_ok() && b.is_ok());
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_is_shared() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    let load = || todoist.load(&pool, "shared", "new");
    // The job takes the same turns, even without a claim.
    let (a, b, c, job) = tokio::join!(load(), load(), load(), todoist.job(false, "shared", "new"));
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
        let start = Instant::now();
        let answer = todoist.load(&pool, "failed", kind).await;
        assert_eq!(answer.err(), Some(error));
        // A refusal counts only after another process had time to save a token.
        assert!(error != Reconnect || start.elapsed() >= SETTLE);
        assert_eq!(stored(&pool, "failed").await.data, before);
    }
    // The next request may try again at once.
    assert!(todoist.load(&pool, "failed", "new").await.is_ok());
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
        todoist.load(&pool, "waiting", "new"),
        todoist.job(true, "waiting", "new"),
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
        todoist.hold(&user);
        let other = todoist.elsewhere(first, &user, "new").await;
        let own = async {
            match second {
                "job" => todoist.job(true, &user, "new").await.unwrap(),
                _ => todoist.load(&pool, &user, "new").await.ok().unwrap().access,
            }
        };
        // Long enough for the second one to find the claim. If it comes later, it
        // finds the token instead, which is right as well.
        let answer = async {
            sleep(Duration::from_secs(1)).await;
            todoist.release(&user);
        };
        let (own, ()) = tokio::join!(own, answer);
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
// refresh token, and saves it only after the second one has asked as well.
#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_keeps_the_only_new_refresh_token() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    todoist.hold("unclaimed-1");
    todoist.hold("unclaimed-2");
    let both_asked = async |times, user| {
        todoist.called(times).await;
        todoist.release(user);
    };
    let other = todoist
        .elsewhere("job without claims", "unclaimed-1", "new")
        .await;
    let (own, ()) = tokio::join!(
        todoist.load(&pool, "unclaimed-1", "new"),
        both_asked(2, "unclaimed-1")
    );
    assert_eq!(own.ok().unwrap().access, "access-0");
    assert_eq!(other.await.unwrap(), "access-0");
    assert_eq!(todoist.calls(), 2);
    let expected = pair("access-0", "refresh-0");
    assert_eq!(tokens(&pool, "unclaimed-1").await, expected);

    let other = todoist.elsewhere("request", "unclaimed-2", "new").await;
    let (own, ()) = tokio::join!(
        todoist.job(false, "unclaimed-2", "new"),
        both_asked(4, "unclaimed-2")
    );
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
        todoist.hold(user);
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
            todoist.release(user);
        };
        let refresh = async {
            match n {
                0 => todoist.load(&pool, user, "new").await.ok().unwrap().access,
                _ => todoist.job(true, user, "new").await.unwrap(),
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
    todoist.hold("overtaken");
    let (token, ()) = tokio::join!(todoist.load(&pool, "overtaken", "new"), async {
        todoist.called(1).await;
        store_elsewhere(&pool, "overtaken").await;
        todoist.release("overtaken");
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
        todoist.hold(user);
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
            store_during_a_look(&todoist, user).await;
        };
        assert_eq!(tokio::join!(refresh, newer).0, "elsewhere");
    }
}

// The process that received the new refresh token died before it saved it.
#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_never_saves_the_old_refresh_token_again() {
    let (pool, todoist) = (pool().await, Todoist::start().await);
    for user in ["crashed-1", "crashed-2"] {
        let (_, refresh) = tokens(&pool, user).await;
        let url = format!("{}/oauth/access_token", todoist.account(user, "new"));
        let sent = Client::new().post(url).form(&[("refresh_token", refresh)]);
        assert!(sent.send().await.unwrap().status().is_success());
    }
    let before = tokens(&pool, "crashed-1").await;
    let (token, job) = tokio::join!(
        todoist.load(&pool, "crashed-1", "new"),
        todoist.job(true, "crashed-2", "new")
    );
    assert_eq!((token.err(), job), (Some(Unreachable), Err(())));
    for user in ["crashed-1", "crashed-2"] {
        assert_eq!(tokens(&pool, user).await, before);
        assert!(!stored(&pool, user).await.valid);
    }
    // Later Todoist revokes the connection, and only then it has to be renewed.
    todoist.end_window();
    let (token, job) = tokio::join!(
        todoist.load(&pool, "crashed-1", "new"),
        todoist.job(true, "crashed-2", "new")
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
    // Impatient too, so that saving fails a few times.
    let pool = pool_with("km_refresh_writer", Duration::from_millis(500)).await;
    let todoist = Todoist::start().await;
    todoist.hold("busy");
    let busy = async {
        todoist.called(1).await;
        let held = every_connection(&pool).await;
        todoist.release("busy");
        sleep(Duration::from_secs(2)).await;
        drop(held);
    };
    let (token, ()) = tokio::join!(todoist.load(&pool, "busy", "new"), busy);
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
    todoist.hold("closed-1");
    todoist.hold("closed-2");
    let (token, ()) = tokio::join!(todoist.load(&closed, "closed-1", "new"), async {
        todoist.called(1).await;
        closed.close().await;
        todoist.release("closed-1");
    });
    assert_eq!(token.err(), Some(Unreachable));
    let worker = pool_as("km_test_worker").await;
    let origin = todoist.account("closed-2", "new");
    let job = rehearse_refresh(&worker, Some(open.clone()), "closed-2", origin);
    let (token, ()) = tokio::join!(job, async {
        todoist.called(2).await;
        worker.close().await;
        todoist.release("closed-2");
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
    let load = || todoist.load(&pool, "left", "new");
    todoist.hold("left");
    tokio::select! {
        _ = load() => panic!("answered too early"),
        () = todoist.called(1) => {}
    }
    todoist.release("left");
    assert_eq!(load().await.ok().unwrap().access, "access-0");
    assert_eq!(todoist.calls(), 1);
}
