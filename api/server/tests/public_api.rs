#![cfg(feature = "queue-rehearsal")]
//! Start the standalone executable with isolated workers.
use reqwest::{Client, RequestBuilder, Response, header};
use serde_json::{Value, json};
use sqlx::Connection;
use std::{
    env,
    process::{Child, Command, Stdio},
    time::Duration,
};

#[path = "direct/account.rs"]
mod direct_account;
#[path = "direct/account_deletion.rs"]
mod direct_account_deletion;
#[path = "direct/answers.rs"]
mod direct_answers;
#[path = "direct/app_fitness.rs"]
mod direct_app_fitness;
#[path = "direct/app_nutrition.rs"]
mod direct_app_nutrition;
#[path = "direct/app_smoke.rs"]
mod direct_app_smoke;
#[path = "direct/app_tasks.rs"]
mod direct_app_tasks;
#[path = "direct/busy.rs"]
mod direct_busy;
#[path = "direct/busy_media.rs"]
mod direct_busy_media;
#[path = "direct/busy_people.rs"]
mod direct_busy_people;
#[path = "direct/busy_reads.rs"]
mod direct_busy_reads;
#[path = "direct/busy_week.rs"]
mod direct_busy_week;
#[path = "direct/connector_handshake.rs"]
mod direct_connector_handshake;
#[path = "direct/connectors.rs"]
mod direct_connectors;
#[path = "direct/filters.rs"]
mod direct_filters;
#[path = "direct/fitness.rs"]
mod direct_fitness;
#[path = "direct/food_limits.rs"]
mod direct_food_limits;
#[path = "direct/food_servers.rs"]
mod direct_food_servers;
#[path = "direct/limits.rs"]
mod direct_limits;
#[path = "direct/media.rs"]
mod direct_media;
#[path = "direct/music.rs"]
mod direct_music;
#[path = "direct/nutrition.rs"]
mod direct_nutrition;
#[path = "direct/picture_changes.rs"]
mod direct_picture_changes;
#[path = "direct/reads.rs"]
mod direct_reads;
#[path = "direct/repeats.rs"]
mod direct_repeats;
#[path = "direct/sharing.rs"]
mod direct_sharing;
#[path = "direct/social.rs"]
mod direct_social;
#[path = "direct/task_limits.rs"]
mod direct_task_limits;
#[path = "direct/task_order.rs"]
mod direct_task_order;
#[path = "direct/tasks.rs"]
mod direct_tasks;
#[path = "direct/unusual.rs"]
mod direct_unusual;
#[path = "direct/uploads.rs"]
mod direct_uploads;
#[path = "direct/week.rs"]
mod direct_week;
/// Where the program listens. `api/parity/ci.sh` chooses the port.
struct Address;
impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "http://127.0.0.1:{}", port("PARITY_API_PORT"))
    }
}
const URL: Address = Address;
const ORIGIN: &str = "https://kamille.app";
const LOGIN: &str = "/api/auth/sign-in/email";
const LABELS: &str = "/api/tasks/labels";
const FOODS: &str = "/api/v1/nutrition/foods/recent";
struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn port(variable: &str) -> u16 {
    env::var(variable).unwrap().parse().unwrap()
}

/// Which copy of the databases and which number of Redis a test has to itself. Without one it
/// has the first ones, which `api/parity/ci.sh` looks at afterwards.
fn copy() -> Option<u16> {
    Some(env::var("PARITY_COPY").ok()?.parse().unwrap())
}

fn database(role: &str, variable: &str) -> String {
    let password = parity_password(variable);
    let mut db = if matches!(role, "jobs" | "push") {
        "kamille_parity_jobs"
    } else {
        "kamille_api_test"
    }
    .to_owned();
    if let Some(copy) = copy() {
        db += &format!("_{copy}");
    }
    let port = port("PARITY_DB_PORT");
    format!("postgresql://kamille_parity_{role}:{password}@127.0.0.1:{port}/{db}")
}

fn parity_password(variable: &str) -> String {
    let password = env::var(variable).unwrap();
    assert!(password.len() == 48 && password.bytes().all(|b| b.is_ascii_hexdigit()));
    password
}

async fn check(request: RequestBuilder, status: u16) -> Response {
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), status, "{}", response.url().path());
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert!(!response.headers().contains_key("x-kamille-route"));
    if status >= 400 {
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    }
    response
}

fn redis_url() -> String {
    let port = env::var("PARITY_REDIS_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let password = parity_password("PARITY_REDIS_PASSWORD");
    let number = copy().unwrap_or(0);
    format!("redis://:{password}@127.0.0.1:{port}/{number}")
}

async fn check_worker_metrics() {
    let mut redis = redis::Client::open(redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let (payload, ttl): (String, i64) = redis::pipe()
        .cmd("GET")
        .arg("kamille:system:api")
        .cmd("TTL")
        .arg("kamille:system:api")
        .query_async(&mut redis)
        .await
        .unwrap();
    assert!((1..=120).contains(&ttl));
    let metrics: Value = serde_json::from_str(&payload).unwrap();
    let mut fields: Vec<_> = metrics
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "bad",
            "healthy",
            "lastSeenAt",
            "limit",
            "missing",
            "rss",
            "startedAt",
            "version"
        ]
    );
    assert!(metrics["healthy"].is_boolean());
    assert!(metrics["version"].is_null());
}

fn client() -> Client {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(25))
        .build()
        .unwrap()
}

async fn start(client: &Client, auth_url: &str, paused: bool) -> Server {
    start_behind(client, auth_url, paused, None).await
}

/// Start the server as another installation has it. An empty setting is not there.
async fn start_set_up(client: &Client, auth_url: &str, settings: &[(&str, &str)]) -> Server {
    start_with(client, auth_url, false, None, settings).await
}

/// Start the server. With a `proxy`, its requests to other hosts go there, and those to the
/// services that have a stand-in do so directly.
async fn start_behind(
    client: &Client,
    auth_url: &str,
    paused: bool,
    proxy: Option<&str>,
) -> Server {
    start_with(client, auth_url, paused, proxy, &[]).await
}

async fn start_with(
    client: &Client,
    auth_url: &str,
    paused: bool,
    proxy: Option<&str>,
    settings: &[(&str, &str)],
) -> Server {
    // The sign-in windows are in the database, so a restart alone does not end
    // them. They count per address, and every group here has the same one.
    let mut auth = sqlx::PgConnection::connect(auth_url).await.unwrap();
    sqlx::query("DELETE FROM public.verification WHERE identifier='auth-ip'")
        .execute(&mut auth)
        .await
        .unwrap();
    auth.close().await.unwrap();
    // The local harness snapshots this artifact before running multiple servers.
    // Another Cargo invocation can replace target/debug/kamille-api mid-test.
    let executable = env::var_os("PARITY_API_BINARY")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_kamille-api").into());
    let mut command = Command::new(executable);
    command.env_clear().env("EMAIL_DELIVERY", "off");
    if let Some(proxy) = proxy {
        command.env("HTTP_PROXY", proxy).env("HTTPS_PROXY", proxy);
        let stand_in = proxy.trim_start_matches("http://");
        command.env("KAMILLE_REHEARSAL_STAND_IN", stand_in);
        command.env("NO_PROXY", "127.0.0.1");
    }
    if !paused {
        command
            .env("REDIS_URL", redis_url())
            .env(
                "KAMILLE_JOBS_DATABASE_URL",
                database("jobs", "JOBS_PARITY_DB_PASSWORD"),
            )
            .env(
                "KAMILLE_PUSH_DATABASE_URL",
                database("push", "PUSH_PARITY_DB_PASSWORD"),
            )
            .env("KAMILLE_RUST_PUSH", "0");
        for flag in [
            "KAMILLE_STANDALONE",
            "KAMILLE_RUST_JOBS",
            "KAMILLE_RUST_PICTURES",
            "KAMILLE_RUST_BOOK_IMPORTS",
            "KAMILLE_RUST_LETTERBOXD",
            "KAMILLE_RUST_TODOIST",
            "KAMILLE_RUST_HARDCOVER",
            "KAMILLE_RUST_HEVY_EXPORT",
            "KAMILLE_RUST_GITHUB_SYNC",
        ] {
            command.env(flag, "1");
        }
    }
    // A paused server must not try this login.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    silent.set_nonblocking(true).unwrap();
    let writer = if paused {
        let port = silent.local_addr().unwrap().port();
        format!("postgresql://writer:synthetic@127.0.0.1:{port}/kamille?sslmode=disable")
    } else {
        database("writer", "WRITER_PARITY_DB_PASSWORD")
    };
    let mut server = Server(
        command
            .env("GOOGLE_CALENDAR_CLIENT_ID", "synthetic-id")
            .env("GOOGLE_CALENDAR_CLIENT_SECRET", "synthetic-secret")
            .env("HARDCOVER_CLIENT_ID", "synthetic-id")
            .env("HARDCOVER_CLIENT_SECRET", "synthetic-secret")
            .env("WHOOP_CLIENT_ID", "synthetic-id")
            .env("WHOOP_CLIENT_SECRET", "synthetic-secret")
            .env("STRAVA_CLIENT_ID", "synthetic-id")
            .env("STRAVA_CLIENT_SECRET", "synthetic-secret")
            .env("TODOIST_CLIENT_SECRET", "synthetic-hook")
            .env("STRAVA_WEBHOOK_VERIFY_TOKEN", "synthetic-verify")
            .env("STRAVA_WEBHOOK_SUBSCRIPTION_ID", "1234")
            .env("GITHUB_APP_CLIENT_ID", "synthetic-id")
            .env("GITHUB_APP_CLIENT_SECRET", "synthetic-secret")
            .env("GITHUB_APP_SLUG", "kamille-test")
            .env("SPOTIFY_CLIENT_ID", "synthetic-id")
            .env("SPOTIFY_CLIENT_SECRET", "synthetic-secret")
            .env(
                "INTEGRATIONS_KMS_KEY",
                "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=",
            )
            .env("S3_BUCKET", "images")
            .env("S3_REGION", "auto")
            .env("S3_ENDPOINT", "https://storage.example.test")
            .env("S3_ACCESS_KEY_ID", "synthetic")
            .env("S3_SECRET_ACCESS_KEY", "synthetic-only")
            .stdout(Stdio::null())
            .env("KAMILLE_API_BIND", "127.0.0.1")
            .env("PORT", port("PARITY_API_PORT").to_string())
            .env("KAMILLE_API_WRITER_PAUSED", if paused { "1" } else { "0" })
            .env(
                "DATABASE_URL",
                database("reader", "READER_PARITY_DB_PASSWORD"),
            )
            .env("KAMILLE_AUTH_DATABASE_URL", auth_url)
            .env("KAMILLE_API_WRITE_DATABASE_URL", writer)
            .env(
                "BETTER_AUTH_SECRET",
                "synthetic-direct-only-test-session-key",
            )
            .envs(settings.iter().copied())
            .spawn()
            .unwrap(),
    );
    let get = |path: &str| client.get(format!("{URL}{path}"));
    for _ in 0..450 {
        assert!(server.0.try_wait().unwrap().is_none());
        if get("/readyz").send().await.is_ok_and(|r| r.status() == 200) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(server.0.try_wait().unwrap().is_none());
    check(get("/readyz"), 200).await;
    assert_eq!(
        silent.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    server
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn without_gateway() {
    let auth_url = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let client = client();
    let get = |path: &str| client.get(format!("{URL}{path}"));
    let post = |path: &str| client.post(format!("{URL}{path}"));
    let server = start(&client, &auth_url, false).await;
    let login = || {
        post(LOGIN).json(&json!({"email":"auth-parity@example.test","password":"Café parity 42"}))
    };
    check(login().header("origin", "https://other.example"), 403).await;
    check(
        login()
            .header("origin", ORIGIN)
            .header("sec-fetch-site", "cross-site"),
        403,
    )
    .await;
    check(post(LOGIN).body(vec![b'x'; 65537]), 413).await;
    check(
        post("/api/auth/sign-in/social").header("origin", ORIGIN),
        404,
    )
    .await;
    check(get("/api/auth/callback/google"), 404).await;
    check(get("/api/auth/reset-password/%2F"), 404).await;
    check(
        post("/api/auth/reset-password")
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .body("{"),
        400,
    )
    .await;
    check(
        login()
            .header("origin", ORIGIN)
            .header("origin", "https://example.com"),
        403,
    )
    .await;
    check(
        get("/api/tasks/projects").header("x-kamille-auth-key", "forged"),
        401,
    )
    .await;
    check(
        get(LABELS)
            .header("x-kamille-user", "auth-parity")
            .bearer_auth("untrusted"),
        401,
    )
    .await;
    let browser = check(
        login()
            .header("origin", ORIGIN)
            .header("x-kamille-client-ip", "192.0.2.1"),
        200,
    )
    .await;
    assert!(!browser.headers().contains_key("set-auth-token"));
    let cookies: Vec<_> = browser
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert_eq!(cookies.len(), 5);
    assert!(cookies[..3].iter().all(|c| c.ends_with("Partitioned")));
    assert!(cookies[3].starts_with("__Secure-better-auth.known_device="));
    assert!(cookies[3].contains("Path=/api; HttpOnly; SameSite=Strict; Secure; Max-Age="));
    assert!(cookies[4].contains("HttpOnly; SameSite=Lax; Secure"));
    let cookie = cookies[4].split(';').next().unwrap();
    let web = |path: &str| get(path).header("cookie", cookie);
    let app = check(login(), 200).await;
    assert!(!app.headers().contains_key(header::SET_COOKIE));
    let token = app.headers()["set-auth-token"].to_str().unwrap();
    let mobile = || get(FOODS).bearer_auth(token);
    let account = check(web("/api/auth/get-session"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(account["user"]["id"], "auth-parity");
    let pool = sqlx::PgPool::connect(&auth_url).await.unwrap();
    let peer:String = sqlx::query_scalar("UPDATE public.session SET updated_at=updated_at-interval '2 days',expires_at=expires_at-interval '2 days' WHERE id=$1 RETURNING ip_address")
        .bind(account["session"]["id"].as_str().unwrap()).fetch_one(&pool).await.unwrap();
    assert_eq!(peer, "127.0.0.1");
    sqlx::query(r#"UPDATE public."user" SET last_active_at=NULL WHERE id='auth-parity'"#)
        .execute(&pool)
        .await
        .unwrap();
    let labels = check(web(LABELS).bearer_auth("invalid"), 200).await;
    assert_eq!(
        labels.headers().get_all(header::SET_COOKIE).iter().count(),
        4
    );
    let active: bool = sqlx::query_scalar(
        r#"SELECT last_active_at IS NOT NULL FROM public."user" WHERE id='auth-parity'"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(active);
    let erase = |payload: Value| {
        client
            .post(format!("{URL}/api/account/delete"))
            .header("origin", ORIGIN)
            .header("cookie", cookie)
            .json(&payload)
    };
    for (status, body, code) in [
        (
            400,
            json!({"confirmUsername":"auth-linked","userId":"auth-linked"}),
            "confirm_mismatch",
        ),
        (
            400,
            json!({"confirmUsername":"auth-parity@example.test"}),
            "password_required",
        ),
        (
            403,
            json!({"confirmUsername":"@AUTH-PARITY@example.test","password":"incorrect"}),
            "wrong_password",
        ),
    ] {
        let reply = check(erase(body), status)
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(reply["code"], code);
    }

    let bootstrap = "/api/dashboard/bootstrap";
    let guest = check(get(bootstrap), 401).await;
    assert_eq!(
        guest.headers()["cross-origin-resource-policy"],
        "same-origin"
    );
    assert_eq!(guest.json::<Value>().await.unwrap(), json!({"user":null}));
    check(web(bootstrap).header("origin", "https://example.com"), 403).await;
    check(web(bootstrap).header("sec-fetch-site", "cross-site"), 403).await;
    let data = check(web(bootstrap), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(data["user"]["id"], "auth-parity");
    assert_eq!(data["user"].as_object().unwrap().len(), 8);
    assert!(data["user"].get("emailVerified").is_none());
    assert_eq!(data.get("storedTimeZone"), Some(&Value::Null));
    let refresh = check(web("/api/dashboard/bootstrap?timeZone=0&timeZone=1"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    // Calendar has credentials but this user lacks its flag. Todoist only
    // has a webhook secret.
    let providers = json!(["github", "hardcover", "hevy", "spotify", "strava", "whoop"]);
    assert_eq!(data["availableProviders"], providers);
    assert_eq!(
        refresh,
        json!({"user":data["user"],"availableProviders":providers})
    );
    let directory = check(
        web("/api/integrations/providers").header("x-kamille-providers", "111"),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    let mut listed: Vec<_> = directory
        .as_object()
        .unwrap()
        .values()
        .flat_map(|category| category.as_array().unwrap())
        .map(|item| item["slug"].as_str().unwrap())
        .collect();
    listed.sort_unstable();
    assert_eq!(json!(listed), providers);
    assert!(!directory.to_string().contains("synthetic-secret"));
    check(web("/api/integrations/todoist/connect"), 404).await;
    check(web("/api/integrations/strava/stored"), 200).await;

    let file = |i| format!("/api/files/40000000-0000-4000-8000-00000000000{i}/view");
    check(get(&file(1)), 404).await;
    check(web(&file(2)), 404).await;
    check(web(&file(4)), 404).await;
    for (req, ttl) in [(web(&file(1)), "345600"), (get(&file(3)), "1200")] {
        let redirect = req.send().await.unwrap();
        assert_eq!(redirect.status(), 302);
        assert_eq!(redirect.headers()[header::VARY], "Cookie");
        let target =
            url::Url::parse(redirect.headers()[header::LOCATION].to_str().unwrap()).unwrap();
        assert_eq!(target.host_str(), Some("storage.example.test"));
        assert!(
            target
                .query_pairs()
                .any(|(k, v)| k == "X-Amz-Expires" && v == ttl)
        );
    }
    let data = labels.json::<Value>().await.unwrap();
    assert_eq!(data["labels"].as_array().unwrap().len(), 1);
    assert_eq!(data["labels"][0]["name"], "Owned");
    check(web("/api/tasks/filters"), 200).await;
    check(web("/api/tasks/view-options"), 200).await;
    task_reads(&client, cookie, token).await;
    let reader = sqlx::PgPool::connect(&database("reader", "READER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let revision: i64 =
        sqlx::query_scalar("SELECT revision::bigint FROM task_changes WHERE user_id='auth-parity'")
            .fetch_one(&reader)
            .await
            .unwrap();
    assert_eq!(
        revision, 8,
        "Only the winning Inbox creation advances the revision"
    );
    reader.close().await;
    direct_connectors::hooks(&client).await;
    direct_connectors::run(&client, cookie).await;
    // The web fixture just queued Hardcover. Both mobile aliases must respect that cooldown.
    for path in ["books/sync", "connections/hardcover/sync"] {
        let retry = check(
            client
                .post(format!("{URL}/api/v1/{path}"))
                .bearer_auth(token),
            429,
        )
        .await;
        assert!(retry.headers().contains_key("retry-after"));
        assert_eq!(
            retry.json::<Value>().await.unwrap()["error"]["code"],
            "rate_limited"
        );
    }
    direct_account::run(&client, cookie, token).await;
    let streak = || web("/api/streak");
    assert_eq!(
        check(streak(), 200).await.json::<Value>().await.unwrap()["total"],
        0
    );
    let linked_cookie = direct_tasks::run(&client, cookie, token).await;
    direct_connectors::calendar(&client, cookie, &linked_cookie).await;
    check_worker_metrics().await;
    // Exercise the existing cookie across restarts and give the next group
    // its own rate-limit window without loosening the listener's limits.
    drop(server);
    let server = start(&client, &auth_url, false).await;
    direct_app_smoke::run(&client, cookie, token).await;
    direct_app_tasks::run(&client, cookie, token).await;
    drop(server);
    let server = start(&client, &auth_url, false).await;
    direct_filters::run(&client).await;
    let [owner, friend, other] = direct_sharing::people(&client, &pool).await;
    direct_sharing::become_friends(direct_sharing::Way::Web, &owner, &friend, &other).await;
    drop(server);
    let server = start(&client, &auth_url, false).await;
    direct_sharing::become_friends(direct_sharing::Way::App, &owner, &other, &friend).await;
    drop(server);
    let server = start(&client, &auth_url, false).await;
    direct_sharing::end(&owner, &friend, &other).await;
    drop(server);
    let mut server = start(&client, &auth_url, false).await;
    direct_account_deletion::run(&pool, &auth_url, &mut server, &owner, &other).await;
    direct_task_order::run(&owner, &other).await;
    direct_connector_handshake::run(&owner, &other).await;
    drop(server);
    let server = start(&client, &auth_url, false).await;
    direct_nutrition::run(&client, cookie, token).await;
    direct_app_nutrition::run(&client, cookie, token).await;
    let picture_id = direct_uploads::run(&client, cookie).await;
    direct_picture_changes::run(&client, cookie, token, picture_id).await;
    // The picture replay scenarios use the same write budget as social.
    drop(server);
    let server = start(&client, &auth_url, false).await;
    direct_week::run(&client, cookie).await;
    direct_social::run(&client, cookie, &linked_cookie).await;
    drop(server);
    let server = start(&client, &auth_url, false).await;
    direct_fitness::run(&client, cookie, token).await;
    direct_app_fitness::run(&client, cookie, token).await;
    direct_app_fitness::refusals(&client, token).await;
    direct_app_fitness::over_limits(&client, &pool).await;
    drop(server);
    let server = start(&client, &auth_url, false).await;
    direct_media::run(&client, cookie, token).await;
    direct_music::run(&client, cookie, token).await;
    let linked_login = check(
        post(LOGIN).json(&json!({"email":"auth-linked@example.test","password":"Café parity 42"})),
        200,
    )
    .await;
    let linked_token = linked_login.headers()["set-auth-token"].to_str().unwrap();
    direct_app_smoke::separate_receipts(&client, token, linked_token).await;
    direct_account::health(&client, token).await;
    assert_eq!(
        check(streak(), 200).await.json::<Value>().await.unwrap()["total"],
        1
    );
    direct_repeats::run(&client, cookie).await;
    let foods = check(mobile().header("cookie", "bad=1"), 200).await;
    assert_eq!(
        foods.json::<Value>().await.unwrap(),
        json!({"items":[],"nextCursor":null})
    );
    let rejected = check(web(FOODS), 401).await;
    assert_eq!(rejected.headers()[header::WWW_AUTHENTICATE], "Bearer");
    assert_eq!(
        rejected.json::<Value>().await.unwrap()["error"]["code"],
        "unauthorized"
    );
    check(get(LABELS).bearer_auth(token), 401).await;
    check(
        get(LABELS).header(
            "cookie",
            format!("__Secure-better-auth.session_token={token}"),
        ),
        401,
    )
    .await;
    check(
        get(FOODS).bearer_auth(cookie.split_once('=').unwrap().1),
        401,
    )
    .await;
    check(
        client
            .put(format!("{URL}{LABELS}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN),
        405,
    )
    .await;
    for path in [
        "/api/settings/social",
        "/api/settings/weather",
        "/api/notifications/unread-count",
    ] {
        check(web(path), 200).await;
        check(get(path).bearer_auth(token), 401).await;
    }
    check(
        get("/api/v1/notifications/unread-count").bearer_auth(token),
        200,
    )
    .await;
    check(
        get("/api/v1/fitness/preferences").header("cookie", cookie),
        401,
    )
    .await;

    // These are ordinary public payloads. Neither a gateway assertion nor a
    // client-supplied subject or operation ID is an authority for a write.
    let fitness = "/api/fitness/preferences";
    let change = || {
        post(fitness)
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    check(post(fitness).header("cookie", cookie).json(&json!({})), 403).await;
    check(
        post(fitness)
            .bearer_auth(token)
            .header("origin", ORIGIN)
            .json(&json!({})),
        401,
    )
    .await;
    check(change().body("plain"), 415).await;
    check(change().json(&json!({"fitnessRestSeconds":14})), 400).await;
    check(change().json(&json!({"fitnessWeightUnit":null})), 400).await;
    check(
        change()
            .header("content-type", "application/json")
            .body(vec![b'x'; 1048577]),
        413,
    )
    .await;
    let saved = check(
        change().header("x-kamille-user", "auth-provider").json(
            &json!({"userId":"auth-provider","fitnessWeightUnit":"lbs","fitnessRestSeconds":91}),
        ),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(saved["fitnessWeightUnit"], "lbs");
    assert_eq!(saved["saved"]["fitnessDistanceUnit"], false);
    assert_eq!(
        check(web(fitness), 200)
            .await
            .json::<Value>()
            .await
            .unwrap(),
        saved
    );
    let prefs = check(get("/api/v1/fitness/preferences").bearer_auth(token), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(prefs["defaultRestSeconds"], 91);

    let notices = "/api/v1/settings/notifications";
    let key = "438c220f-9f3c-419a-a530-ccccac55c42d";
    let patch = || client.patch(format!("{URL}{notices}")).bearer_auth(token);
    let body = json!({"summaryEmails":{"weekly":true},"email":{"friends":false},"inApp":{"friendRequests":false}});
    let keyed = || patch().header("idempotency-key", key);
    check(
        client
            .patch(format!("{URL}{notices}"))
            .header("cookie", cookie)
            .json(&body),
        401,
    )
    .await;
    check(patch().json(&body), 422).await;
    check(keyed().header("idempotency-key", key).json(&body), 422).await;
    for (bad, path) in [
        (
            json!({"summaryEmails":{"weekly":1}}),
            "summaryEmails.weekly",
        ),
        (json!({"email":{"friends":null}}), "email.friends"),
        (
            json!({"inApp":{"friendRequests":[]}}),
            "inApp.friendRequests",
        ),
    ] {
        let failure = check(keyed().json(&bad), 422)
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(failure["error"]["issues"][0]["path"], path);
    }
    check(
        keyed().header("content-type", "application/json").body("{"),
        422,
    )
    .await;
    let sent = check(keyed().json(&body), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(sent["summaryEmails"]["weekly"], true);
    assert_eq!(sent["email"]["friends"], false);
    assert_eq!(sent["inApp"]["friendRequests"], false);
    let edits = || {
        client
            .patch(format!("{URL}/api/settings/notifications"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    check(edits().json(&json!({"summaries":{"weekly":"off"}})), 400).await;
    let changed = check(edits().json(&json!({"summaries":{"weekly":false}})), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(changed["summaries"]["weekly"], false);
    let replay = check(keyed().json(&body), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(replay["summaryEmails"]["weekly"], false);
    let rejected = check(keyed().json(&json!({})), 409)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(rejected["error"]["code"], "idempotency_key_reused");
    check(
        client
            .patch(format!("{URL}{notices}?different=1"))
            .bearer_auth(token)
            .header("idempotency-key", key)
            .json(&body),
        409,
    )
    .await;
    check(
        get("/api/internal/jobs").header("x-kamille-auth-key", "forged"),
        404,
    )
    .await;

    // A successful proof from the sole administrator must never delete
    // another user named by the request, or the administrator themselves.
    let admin = check(
        post(LOGIN)
            .header("origin", ORIGIN)
            .json(&json!({"email":"sole-admin@example.test","password":"Café parity 42"})),
        200,
    )
    .await;
    let admin_cookie = admin
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .next_back()
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let refused = check(
        post("/api/account/delete")
            .header("origin", ORIGIN)
            .header("cookie", admin_cookie)
            .json(&json!({
                "confirmUsername": "sole-admin@example.test",
                "password": "Café parity 42",
                "userId": "auth-linked"
            })),
        409,
    )
    .await;
    assert_eq!(refused.json::<Value>().await.unwrap()["code"], "last_admin");
    check(get(LABELS).header("cookie", admin_cookie), 200).await;
    check(get(LABELS).header("cookie", &linked_cookie), 200).await;
    direct_limits::run(&client, &linked_cookie, linked_token).await;

    // Pausing the command pool preserves session access and fails writes closed.
    drop(server);
    let _paused = start(&client, &auth_url, true).await;
    check(web("/api/tasks/projects"), 200).await;
    check(web("/api/tasks?view=inbox"), 200).await;
    check(change().json(&json!({"fitnessRestSeconds":120})), 503).await;
    check(keyed().json(&body), 503).await;
    let tool = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"whoami"}});
    let refused = check(post("/mcp").bearer_auth("example").json(&tool), 503).await;
    assert_eq!(
        refused.json::<Value>().await.unwrap(),
        json!({"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Temporarily unavailable."}})
    );
    direct_reads::imports_while_read_only(&client, &pool).await;
    assert_eq!(
        check(web(fitness), 200)
            .await
            .json::<Value>()
            .await
            .unwrap(),
        saved
    );

    let logout = || post("/api/auth/sign-out").header("cookie", cookie);
    check(logout(), 403).await;
    check(web(LABELS), 200).await;
    check(logout().header("origin", ORIGIN), 200).await;
    check(web(LABELS), 401).await;
    check(mobile(), 200).await;
    check(post("/api/auth/sign-out").bearer_auth(token), 200).await;
    check(mobile(), 401).await;
    for i in 1..=61 {
        let response = get(FOODS)
            .header("x-forwarded-for", format!("192.0.2.{i}"))
            .header("x-kamille-client-ip", format!("192.0.2.{i}"))
            .send()
            .await
            .unwrap();
        if response.status() == 429 {
            assert!(response.headers().contains_key(header::RETRY_AFTER));
            return;
        }
        assert_eq!(response.status(), 401);
    }
    panic!("expected signed-out limit");
}

/// Two accounts, on a program and a database of their own. The groups below wait for the limits
/// of the database most of the time, so `api/parity/ci.sh` runs them beside each other.
async fn while_busy(group: impl AsyncFnOnce(&direct_sharing::Person, &direct_sharing::Person)) {
    let auth_url = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let client = client();
    let _server = start(&client, &auth_url, false).await;
    let pool = sqlx::PgPool::connect(&auth_url).await.unwrap();
    let [friend, _, person] = direct_sharing::people(&client, &pool).await;
    sqlx::query("SELECT sharing_test.befriend($1,$2)")
        .bind(person.id)
        .bind(friend.id)
        .execute(&pool)
        .await
        .unwrap();
    group(&person, &friend).await;
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn busy_tasks() {
    let auth_url = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let client = client();
    let _server = start(&client, &auth_url, false).await;
    let pool = sqlx::PgPool::connect(&auth_url).await.unwrap();
    direct_task_limits::run(&client, &pool).await;
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn busy_food_and_workouts() {
    while_busy(async |person, _| direct_busy::run(person).await).await;
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn busy_people() {
    while_busy(async |person, friend| direct_busy_people::run(person, friend).await).await;
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn busy_media() {
    while_busy(async |person, friend| direct_busy_media::run(person, friend).await).await;
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn busy_week() {
    while_busy(async |person, friend| direct_busy_week::run(person, friend).await).await;
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn busy_reads() {
    while_busy(async |person, _| direct_busy_reads::run(person).await).await;
}

async fn task_reads(client: &Client, cookie: &str, token: &str) {
    const PROJECT: &str = "10000000-0000-4000-8000-000000000001";
    const FOREIGN: &str = "10000000-0000-4000-8000-000000000002";
    const TASK: &str = "30000000-0000-4000-8000-000000000001";
    let url = |path: &str| format!("{URL}/api/tasks{path}");
    let get = |path: &str| client.get(url(path)).header("cookie", cookie);
    let read = |path: &str| {
        let request = get(path);
        async move { check(request, 200).await.json::<Value>().await.unwrap() }
    };
    for path in [
        "/projects",
        "/sections",
        "/search?q=water",
        "?view=inbox",
        &format!("/{TASK}"),
    ] {
        check(client.get(url(path)).bearer_auth(token), 401).await;
    }
    for (query, field) in [
        ("", "view"),
        ("?view=project", "projectId"),
        ("?view=today&today=2026-02-29", "today"),
        ("?view=label&label=two+words", "label"),
        ("?view=inbox&completed=yes", "completed"),
        ("?view=subtasks", "parentTaskId"),
    ] {
        let invalid = check(get(query), 400).await.json::<Value>().await.unwrap();
        assert_eq!(invalid["error"], "Invalid request payload");
        assert!(invalid["details"]["fieldErrors"][field].is_array());
    }
    let (a, b, inbox) = tokio::join!(read("/projects"), read("/projects"), read("?view=inbox"));
    assert_eq!(a, b);
    assert_eq!(inbox, json!({"tasks":[]}));
    assert_eq!(a["projects"].as_array().unwrap().len(), 2);
    assert_eq!(a["projects"][0]["isInbox"], true);
    assert_eq!(a["projects"][0]["name"], "Inbox");
    assert_eq!(a["projects"][1]["id"], PROJECT);
    assert_eq!(a["projects"][1]["openTaskCount"], 1);

    let sections = read("/sections").await;
    assert_eq!(sections["sections"].as_array().unwrap().len(), 1);
    assert_eq!(sections["sections"][0]["projectId"], PROJECT);
    assert_eq!(
        read(&format!("/sections?projectId={PROJECT}")).await,
        sections
    );
    assert_eq!(
        read(&format!("/sections?projectId={FOREIGN}")).await,
        json!({"sections":[]})
    );
    check(get("/sections?projectId=bad"), 404).await;
    check(get(&format!("?view=project&projectId={FOREIGN}")), 404).await;
    check(get("/30000000-0000-4000-8000-000000000002"), 404).await;
    check(get("/invalid"), 404).await;
    let detail = read(&format!("/{TASK}")).await;
    assert_eq!(detail["task"]["id"], TASK);
    assert_eq!(detail["task"]["content"], "Water plants");
    for query in [
        &format!("?view=project&projectId={PROJECT}"),
        "?view=label&label=garden&label=ignore",
        "?view=today&today=2026-05-10",
        "?view=upcoming&today=2026-05-09",
    ] {
        assert_eq!(read(query).await, json!({"tasks":[detail["task"]]}));
    }
    assert_eq!(
        read(&format!("?view=subtasks&parentTaskId={TASK}")).await,
        json!({"tasks":[]})
    );
    assert_eq!(
        read("?view=label&label=garden&completed=true").await,
        json!({"tasks":[]})
    );
    assert_eq!(read("/search?q=w").await, json!({"results":[]}));
    let hits = read("/search?q=wa%00ter&q=ignore").await;
    assert_eq!(hits["results"].as_array().unwrap().len(), 1);
    assert_eq!(hits["results"][0]["task"]["id"], TASK);
}
