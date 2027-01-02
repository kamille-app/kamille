//! The running program, its database and what answers for the services.
use axum::{
    Json, Router,
    body::{Bytes, to_bytes},
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use bullmq::{job_scheduler::RepeatOptions, options::RedisConnectionOptions};
use hmac::{Hmac, Mac};
use kamille_api::{integration_key::Key, jobs::schedules, origin};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{
    collections::BTreeMap,
    env,
    net::SocketAddr,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::{net::TcpListener, sync::watch};

pub const SERVICES: [&str; 7] = [
    "github",
    "hardcover",
    "hevy",
    "spotify",
    "strava",
    "todoist",
    "whoop",
];
const DATABASE: &str = "kamille_parity_connections";
pub const KEY: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
const SECRET: &str = "synthetic-connections-only-session-key";
/// What the program does not write for a person: its own notes about requests.
const OWN: [&str; 5] = [
    "app_problems",
    "kamille_api_provider_jobs",
    "kamille_api_write_claims",
    "route_performance",
    "verification",
];

/// Answers a request with this token and this body, and says what to note of it.
pub type Books = fn(&str, &Value) -> Option<(String, Response)>;

/// The services, as far as a new connection or a disconnect asks them for
/// something. They refuse everything that a sync wants.
#[derive(Default)]
pub struct Outside {
    sent: Mutex<Vec<String>>,
    /// Whether the person put the GitHub app on a repository.
    pub installed: AtomicBool,
    /// Hardcover, for the test that asks it about books.
    pub books: OnceLock<Books>,
    /// The beginnings of the paths for which TMDB does not answer yet.
    held: watch::Sender<Vec<String>>,
}
impl Outside {
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.sent.lock().unwrap())
    }
    /// From now on TMDB notes what it is asked for these, and answers only when they are not held
    /// any more. So nothing that comes of its answer can be there before.
    pub fn hold(&self, paths: &[&str]) {
        let paths = paths.iter().map(|path| path.to_string()).collect();
        self.held.send_replace(paths);
    }
}
/// The id of the new account at every service.
pub const PERSON: u32 = 77;

/// Note each request with the token that it is about and who sends it.
async fn answer(State(outside): State<Arc<Outside>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body: Bytes = to_bytes(body, 1 << 20).await.unwrap();
    let form: BTreeMap<String, String> = url::form_urlencoded::parse(&body).into_owned().collect();
    let json: Value = serde_json::from_slice(&body).unwrap_or_default();
    let sender = parts
        .headers
        .get(header::AUTHORIZATION)
        .map_or("", |v| v.to_str().unwrap());
    let app = format!("Basic {}", STANDARD.encode("synthetic-id:synthetic-secret"));
    let of_app = sender == app
        || form.get("client_id").map(String::as_str) == Some("synthetic-id")
            && form.get("client_secret").map(String::as_str) == Some("synthetic-secret");
    let token = ["code", "token", "refresh_token"]
        .iter()
        .find_map(|name| form.get(*name).map(String::as_str))
        .or(json["access_token"].as_str())
        .or(sender.strip_prefix("Bearer "))
        .or(parts.headers.get("api-key").map(|v| v.to_str().unwrap()))
        .unwrap_or_default();
    let route = format!("{}{}", parts.method, parts.uri.path().replacen('/', " ", 1));
    if parts.uri.path().starts_with("/api.hardcover.app/")
        && let Some(books) = outside.books.get()
    {
        let asked = if form.contains_key("grant_type") {
            json!(form)
        } else {
            json.clone()
        };
        let Some((note, reply)) = books(token, &asked) else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        let by = if of_app { " by the app" } else { "" };
        outside.sent.lock().unwrap().push(format!("{note}{by}"));
        return reply;
    }
    let mut sent = format!("{route} {token}{}", if of_app { " by the app" } else { "" });
    if let Some(back) = form.get("redirect_uri") {
        sent += &format!(" from {back}");
    }
    if let Some(verifier) = form.get("code_verifier") {
        sent += &format!(" for {}", URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)));
    }
    // The key of the installation, and what somebody searches for.
    if route.starts_with("GET api.themoviedb.org/") {
        let query = parts.uri.query().unwrap_or_default();
        outside.sent.lock().unwrap().push(format!("{sent}?{query}"));
        let path = parts.uri.path().split_once("/3/").unwrap().1;
        let free = |held: &Vec<String>| !held.iter().any(|begin| path.starts_with(begin));
        let _ = outside.held.subscribe().wait_for(free).await;
        return super::films::tmdb(path, query);
    }
    outside.sent.lock().unwrap().push(sent);
    if form.get("grant_type").map(String::as_str) != Some("refresh_token")
        && form.contains_key("code")
    {
        let of = |kind: &str| token.replace("-code", kind);
        return Json(
            json!({"access_token":of("-access"),"refresh_token":of("-refresh"),
            "expires_in":7200,"refresh_token_expires_in":7200,"token_type":"Bearer",
            "scope":"given","athlete":{"id":PERSON}}),
        )
        .into_response();
    }
    // Who a person is, a service says for the keys that it just gave.
    let given = token.starts_with("new-") && token.ends_with("-access");
    let asks = |name: &str| given && json["query"].as_str().is_some_and(|q| q.contains(name));
    let user_only = given && form.get("resource_types").map(String::as_str) == Some(r#"["user"]"#);
    match route.as_str() {
        "DELETE api.github.com/applications/synthetic-id/grant"
        | "DELETE api.prod.whoop.com/developer/v2/user/access" => {
            StatusCode::NO_CONTENT.into_response()
        }
        "POST api.hardcover.app/oauth2/revoke"
        | "POST api.todoist.com/api/v1/revoke"
        | "POST www.strava.com/oauth/deauthorize" => Json(json!({})).into_response(),
        "POST www.strava.com/oauth/token" | "POST api.prod.whoop.com/oauth/oauth2/token" => {
            let fresh = |kind: &str| token.replace("refresh", kind);
            let pair = json!({"access_token":fresh("renewed"),"refresh_token":fresh("rotated"),"expires_in":3600});
            Json(pair).into_response()
        }
        "POST api.github.com/graphql" if asks("KamilleViewer") => {
            let viewer = json!({"id":"V","databaseId":PERSON,"login":"new-login","createdAt":"2020-01-01T00:00:00Z"});
            Json(json!({"data":{"viewer":viewer}})).into_response()
        }
        "GET api.github.com/user/installations" if given => {
            let count = u8::from(outside.installed.load(Relaxed));
            Json(json!({"total_count":count,"installations":[]})).into_response()
        }
        "POST api.hardcover.app/v1/graphql" if asks("KamilleMe") => {
            Json(json!({"data":{"me":[{"id":PERSON}]}})).into_response()
        }
        "GET api.spotify.com/v1/me" if given => {
            Json(json!({"id":PERSON.to_string()})).into_response()
        }
        "POST api.todoist.com/api/v1/sync" if user_only => {
            Json(json!({"user":{"id":PERSON.to_string()}})).into_response()
        }
        "GET api.prod.whoop.com/developer/v2/user/profile/basic" if given => {
            Json(json!({"user_id":PERSON})).into_response()
        }
        "GET api.hevyapp.com/v1/workouts" if token == "new-hevy-access" => {
            Json(json!({"page":1,"page_count":1,"workouts":[]})).into_response()
        }
        "GET api.hevyapp.com/v1/workouts" => StatusCode::UNAUTHORIZED.into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn password(variable: &str) -> String {
    let password = env::var(variable).unwrap();
    assert!(password.len() == 48 && password.bytes().all(|b| b.is_ascii_hexdigit()));
    password
}
/// Only a database of this name on this machine, whatever the caller asks for.
fn owner_url() -> url::Url {
    let url: url::Url = env::var("CONNECTIONS_OWNER_URL").unwrap().parse().unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    assert_eq!(url.path(), format!("/{DATABASE}"));
    assert_eq!(url.query(), None);
    url
}
fn database(role: &str, variable: &str) -> String {
    let (port, password) = (owner_url().port().unwrap(), password(variable));
    format!("postgresql://kamille_parity_{role}:{password}@127.0.0.1:{port}/{DATABASE}")
}
fn redis() -> String {
    let port: u16 = env::var("PARITY_REDIS_PORT").unwrap().parse().unwrap();
    format!(
        "redis://:{}@127.0.0.1:{port}/3",
        password("PARITY_REDIS_PASSWORD")
    )
}

/// Install the schedules so that none runs before tomorrow: only what the test
/// asks for may change a row.
async fn postpone() {
    let conn = RedisConnectionOptions::new().url(redis());
    schedules::install(&conn, false).await.unwrap();
    let tomorrow = chrono::Utc::now() + chrono::Days::new(1);
    for name in schedules::QUEUES {
        let queue = schedules::connect(name, &conn).await.unwrap();
        for old in queue.get_job_schedulers(0, -1, true).await.unwrap() {
            let repeat = RepeatOptions {
                pattern: old.pattern,
                tz: old.tz,
                start_date: Some(tomorrow.timestamp_millis() as u64),
                ..Default::default()
            };
            let options = serde_json::from_value(old.opts.unwrap()).unwrap();
            queue
                .upsert_job_scheduler(&old.key, repeat, Some(&old.name), old.data, Some(options))
                .await
                .unwrap();
        }
        queue.close().await;
    }
}

pub struct Site {
    base: String,
    client: reqwest::Client,
    pub owner: PgPool,
    pub outside: Arc<Outside>,
    /// The requests that were on their way to somewhere else.
    pub lost: Arc<Mutex<u32>>,
    server: Child,
}
impl Drop for Site {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}
impl Site {
    /// Start the program on a database with the data of data.sql.
    pub async fn start() -> Self {
        Self::start_with(None).await
    }
    /// The same with a storage on this machine, which the program takes only for a site
    /// that is on this machine too. The requests of `app` do not name the site.
    pub async fn start_with(storage: Option<SocketAddr>) -> Self {
        Self::start_as(storage, &[]).await
    }
    /// The same with more settings.
    pub async fn start_as(storage: Option<SocketAddr>, settings: &[(&str, &str)]) -> Self {
        let owner = PgPool::connect(owner_url().as_str()).await.unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER IF EXISTS hold_syncs ON public.kamille_api_sync_jobs;
             DROP TRIGGER IF EXISTS hold_refreshes ON public.kamille_api_fitness_effects",
        )
        .execute(&owner)
        .await
        .unwrap();
        sqlx::raw_sql(r#"TRUNCATE public."user",public.books,public.storage_files,public.storage_erasures,public.apple_health_samples,public.apple_health_connections,public.app_problems,public.verification CASCADE"#)
            .execute(&owner)
            .await
            .unwrap();
        let mut tx = owner.begin().await.unwrap();
        sqlx::raw_sql(include_str!("data.sql"))
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        store_tokens(&owner).await;

        let outside = Arc::new(Outside::default());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stand_in = listener.local_addr().unwrap();
        let app = Router::new().fallback(answer).with_state(outside.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let lost = Arc::new(Mutex::new(0));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy = format!("http://{}", listener.local_addr().unwrap());
        let count = lost.clone();
        tokio::spawn(async move {
            while listener.accept().await.is_ok() {
                *count.lock().unwrap() += 1;
            }
        });

        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let mut command = Command::new(env::var("PARITY_API_BINARY").unwrap());
        command
            .env_clear()
            .stdout(Stdio::null())
            .env("KAMILLE_REHEARSAL_STAND_IN", stand_in.to_string())
            .env("HTTP_PROXY", &proxy)
            .env("HTTPS_PROXY", &proxy)
            .env("NO_PROXY", "127.0.0.1")
            .env("EMAIL_DELIVERY", "off")
            .env("KAMILLE_API_BIND", "127.0.0.1")
            .env("PORT", port.to_string())
            .env("BETTER_AUTH_SECRET", SECRET)
            .env("INTEGRATIONS_KMS_KEY", KEY)
            .env("GITHUB_APP_SLUG", "kamille-test")
            .env("TMDB_API_READ_ACCESS_TOKEN", "synthetic-films")
            .env("S3_BUCKET", "images")
            .env("S3_REGION", "auto")
            .env("S3_ENDPOINT", "https://storage.example.test")
            .env("S3_ACCESS_KEY_ID", "synthetic")
            .env("S3_SECRET_ACCESS_KEY", "synthetic-only")
            .envs(settings.iter().copied());
        if let Some(address) = storage {
            command
                .env("S3_ENDPOINT", format!("http://{address}"))
                .env("KAMILLE_LOCAL_HTTP", "1");
        }
        for (name, role, password) in [
            ("DATABASE_URL", "reader", "READER_PARITY_DB_PASSWORD"),
            (
                "KAMILLE_API_WRITE_DATABASE_URL",
                "writer",
                "WRITER_PARITY_DB_PASSWORD",
            ),
            (
                "KAMILLE_AUTH_DATABASE_URL",
                "auth",
                "AUTH_PARITY_DB_PASSWORD",
            ),
        ] {
            command.env(name, database(role, password));
        }
        for service in [
            "GITHUB_APP",
            "HARDCOVER",
            "SPOTIFY",
            "STRAVA",
            "TODOIST",
            "WHOOP",
        ] {
            command
                .env(format!("{service}_CLIENT_ID"), "synthetic-id")
                .env(format!("{service}_CLIENT_SECRET"), "synthetic-secret");
        }
        postpone().await;
        command
            .env("REDIS_URL", redis())
            .env("KAMILLE_RUST_PICTURES", "1")
            .env(
                "KAMILLE_JOBS_DATABASE_URL",
                database("jobs", "JOBS_PARITY_DB_PASSWORD"),
            )
            .env(
                "KAMILLE_PUSH_DATABASE_URL",
                database("push", "PUSH_PARITY_DB_PASSWORD"),
            );
        let mut site = Self {
            base: format!("http://127.0.0.1:{port}"),
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .timeout(Duration::from_secs(40))
                .build()
                .unwrap(),
            owner,
            outside,
            lost,
            server: command.spawn().unwrap(),
        };
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            assert!(site.server.try_wait().unwrap().is_none(), "the API ended");
            assert!(Instant::now() < until, "the API does not get ready");
            let ready = site.client.get(format!("{}/readyz", site.base)).send();
            if ready.await.is_ok_and(|r| r.status() == 200) {
                return site;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// `app` has the token of the phone app, `web`, `new` and `stays` the cookie of the website.
    pub fn request(&self, who: &str, route: &str) -> reqwest::RequestBuilder {
        let (method, path) = route.split_once(' ').unwrap();
        let request = self
            .client
            .request(method.parse().unwrap(), format!("{}{path}", self.base));
        let sign = |token: &str| {
            let mut mac = Hmac::<Sha256>::new_from_slice(SECRET.as_bytes()).unwrap();
            mac.update(token.as_bytes());
            format!("{token}.{}", STANDARD.encode(mac.finalize().into_bytes()))
        };
        match who {
            "web" | "new" | "stays" => request.header("origin", origin::DEFAULT).header(
                "cookie",
                format!("__Secure-better-auth.session_token={}", sign(who)),
            ),
            "app" => request.bearer_auth(sign("app_app")),
            _ => request.header("origin", origin::DEFAULT),
        }
    }
    pub async fn ask(&self, who: &str, route: &str) -> (u16, header::HeaderMap, Value) {
        let response = self.request(who, route).send().await.unwrap();
        let (status, headers) = (response.status().as_u16(), response.headers().clone());
        let body = response.bytes().await.unwrap();
        (
            status,
            headers,
            serde_json::from_slice(&body).unwrap_or_default(),
        )
    }

    /// Every row that is not a note of the program about itself.
    pub async fn rows(&self) -> Rows {
        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT tablename::text FROM pg_tables WHERE schemaname='public' AND tablename<>ALL($1) ORDER BY 1",
        )
        .bind(OWN)
        .fetch_all(&self.owner)
        .await
        .unwrap();
        let sql = tables
            .iter()
            .map(|t| {
                format!(
                    "SELECT '{t}',to_jsonb(t)-'updated_at'-'last_active_at' FROM public.\"{t}\" t"
                )
            })
            .collect::<Vec<_>>()
            .join(" UNION ALL ");
        // One statement, so all of it is from one moment.
        sqlx::query_as(&sql).fetch_all(&self.owner).await.unwrap()
    }

    /// The jobs of this name in the queue, also those that have ended: the id and the data.
    pub async fn queued(&self, name: &str) -> Vec<(String, Value)> {
        let conn = RedisConnectionOptions::new().url(redis());
        let queue = schedules::connect(schedules::PRIMARY, &conn).await.unwrap();
        let mut jobs = queue.get_jobs(&[], 0, -1, true).await.unwrap();
        queue.close().await;
        // Not those of a schedule.
        jobs.retain(|job| job.name() == name && job.repeat_job_key().is_none());
        jobs.iter()
            .map(|job| (job.id().to_owned(), job.data().clone()))
            .collect()
    }

    /// From now on a sync that someone asks for stays where it is. The workers take only one
    /// whose time has come. The next start ends this.
    pub async fn hold_syncs(&self) {
        sqlx::raw_sql(
            "CREATE OR REPLACE FUNCTION public.hold_syncs() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN NEW.available_at:=now()+interval '1 hour'; RETURN NEW; END $$;
             CREATE TRIGGER hold_syncs BEFORE INSERT OR UPDATE ON public.kamille_api_sync_jobs
             FOR EACH ROW EXECUTE FUNCTION public.hold_syncs()",
        )
        .execute(&self.owner)
        .await
        .unwrap();
    }

    /// From now on a refresh of a workout that someone asks for looks as if another program
    /// took it and did not end it. The next start ends this.
    pub async fn hold_refreshes(&self) {
        sqlx::raw_sql(
            "CREATE OR REPLACE FUNCTION public.hold_refreshes() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN NEW.status:='running'; NEW.lease:=gen_random_uuid(); NEW.lease_until:=now()+interval '1 hour'; RETURN NEW; END $$;
             CREATE TRIGGER hold_refreshes BEFORE INSERT ON public.kamille_api_fitness_effects
             FOR EACH ROW EXECUTE FUNCTION public.hold_refreshes()",
        )
        .execute(&self.owner)
        .await
        .unwrap();
    }

    pub async fn jobs(&self) -> Vec<(String, String, String, uuid::Uuid)> {
        sqlx::query_as("SELECT a.user_id,a.provider_slug,j.reason,j.generation FROM public.kamille_api_sync_jobs j JOIN public.integration_accounts a ON a.id=j.account_id ORDER BY 1,2")
            .fetch_all(&self.owner)
            .await
            .unwrap()
    }
}

/// The keys of every account. Those of `app` have run out.
async fn store_tokens(owner: &PgPool) {
    let key = Key::parse(KEY).unwrap();
    let accounts: Vec<(uuid::Uuid, String, String)> =
        sqlx::query_as("SELECT id,user_id,provider_slug FROM public.integration_accounts")
            .fetch_all(owner)
            .await
            .unwrap();
    assert_eq!(accounts.len(), 3 * SERVICES.len());
    for (id, who, service) in accounts {
        let (access, iv) = key.seal(&format!("{who}-{service}-access")).unwrap();
        let (refresh, nonce) = key.seal(&format!("{who}-{service}-refresh")).unwrap();
        sqlx::query("INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv,expires_at,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,now()+$7*interval '1 hour',now(),now())")
            .bind(id)
            .bind(if service == "hevy" { "api_key" } else { "oauth" })
            .bind(access)
            .bind(iv)
            .bind(refresh)
            .bind(nonce)
            .bind(if who == "app" { -1 } else { 1 })
            .execute(owner)
            .await
            .unwrap();
    }
}

pub type Rows = Vec<(String, Value)>;
/// What changed between two moments, one line for each table and kind of change:
/// `-` for lost rows, `+` for new ones and `~` for other values. Every row must
/// be one of this account: it has one of these marks.
pub fn difference(own: &[String], before: &Rows, after: &Rows) -> Vec<String> {
    let only = |these: &Rows, those: &Rows| -> Rows {
        let mut those = those.clone();
        let mut rest = these.clone();
        rest.retain(|row| match those.iter().position(|other| other == row) {
            Some(at) => {
                those.swap_remove(at);
                false
            }
            None => true,
        });
        rest
    };
    let (lost, mut new) = (only(before, after), only(after, before));
    for (table, row) in lost.iter().chain(&new) {
        let text = row.to_string();
        assert!(
            own.iter().any(|o| text.contains(o)),
            "{table} of another account: {text}"
        );
    }
    let mut lines = BTreeMap::<String, u32>::new();
    for (table, old) in lost {
        let id = if old["id"].is_null() {
            "activity_id"
        } else {
            "id"
        };
        let same =
            |(t, row): &(String, Value)| *t == table && !row[id].is_null() && row[id] == old[id];
        let line = match new.iter().position(same) {
            None => format!("- {table}"),
            Some(at) => {
                let (_, row) = new.swap_remove(at);
                let mut changed = Map::new();
                for (field, value) in row.as_object().unwrap() {
                    if *value != old[field] {
                        let moment = field.ends_with("_at") && !value.is_null();
                        let value = if moment { json!("now") } else { value.clone() };
                        changed.insert(field.clone(), value);
                    }
                }
                format!("~ {table} {}", Value::Object(changed))
            }
        };
        *lines.entry(line).or_default() += 1;
    }
    for (table, _) in new {
        *lines.entry(format!("+ {table}")).or_default() += 1;
    }
    lines
        .into_iter()
        .map(|(line, n)| if n == 1 { line } else { format!("{line} x{n}") })
        .collect()
}
