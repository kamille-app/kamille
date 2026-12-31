#![cfg(unix)]
//! Isolated operator integration test. Only Unix sockets in a private directory.
use axum::{
    Router,
    body::Body,
    http::{
        HeaderMap, Request,
        header::{AUTHORIZATION, COOKIE, SET_COOKIE},
    },
    middleware::{Next, from_fn},
};
use kamille_api::identity::{CookieName, Identity};
use serde_json::json;
use sqlx::PgPool;
use std::{
    fs,
    io::Write,
    net::{IpAddr, Ipv4Addr},
    os::unix::fs::DirBuilderExt,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};
use tower::ServiceExt;

#[path = "cli/demo.rs"]
mod demo;

const SECRET: &str = "synthetic-cli-test-auth-signing-secret";
const EMAIL: &str = "person@example.test";
const ORIGINAL: &str = "original-fixture";
const NEW: &str = "changed-fixture";

// Keep database process configuration independent of ambient PG* variables.
fn postgres_tool(name: &str) -> Command {
    let mut cmd = Command::new(name);
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("LC_ALL", "C");
    cmd
}

struct Cluster(String);
impl Cluster {
    fn new() -> Self {
        let path = format!("/tmp/kamille-cli-{}", uuid::Uuid::new_v4());
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let db = Self(path);
        assert!(
            postgres_tool("initdb")
                .args([
                    "-D",
                    &db.0,
                    "-U",
                    "postgres",
                    "-A",
                    "trust",
                    "--no-locale",
                    "-E",
                    "UTF8"
                ])
                .stdout(Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        assert!(
            postgres_tool("pg_ctl")
                .args([
                    "-D",
                    &db.0,
                    "-l",
                    &format!("{}/log", db.0),
                    "-o",
                    &format!("-h '' -k {} -p 5432", db.0),
                    "-w",
                    "start"
                ])
                .status()
                .unwrap()
                .success()
        );
        assert!(
            db.binary(env!("CARGO_BIN_EXE_kamille-migrate"))
                .status()
                .unwrap()
                .success()
        );
        db
    }

    fn url(&self, role: &str) -> String {
        format!(
            "postgresql://{role}@localhost:5432/postgres?host={}",
            self.0
        )
    }

    fn binary(&self, binary: &str) -> Command {
        let mut cmd = Command::new(binary);
        cmd.env_clear()
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .env("KAMILLE_MIGRATION_DATABASE_URL", self.url("postgres"))
            .env("BETTER_AUTH_SECRET", SECRET);
        cmd
    }

    fn cli(&self, args: &[&str], password: &str, closed: bool, success: bool) -> String {
        let mut cmd = self.binary(env!("CARGO_BIN_EXE_kamille"));
        if closed {
            cmd.env("KAMILLE_REGISTRATION", "closed");
        }
        let mut child = cmd
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(password.as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        let output = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        for value in [SECRET, ORIGINAL, NEW] {
            assert!(!output.contains(value));
        }
        assert_eq!(result.status.success(), success, "{output}");
        output
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        let _ = postgres_tool("pg_ctl")
            .args(["-D", &self.0, "-m", "immediate", "-w", "stop"])
            .status();
        let _ = fs::remove_dir_all(&self.0);
    }
}

// The sign-in routes of the API. Each request comes from another address, so
// that the limits per address stay out of these checks.
fn auth_routes(auth: Identity) -> Router {
    static PEER: AtomicU32 = AtomicU32::new(0);
    Arc::new(auth).direct_auth_routes().layer(from_fn(
        async |mut request: Request<Body>, next: Next| {
            let peer = Ipv4Addr::from_bits(
                Ipv4Addr::new(198, 18, 0, 1).to_bits() + PEER.fetch_add(1, Ordering::Relaxed),
            );
            request.extensions_mut().insert(IpAddr::from(peer));
            next.run(request).await
        },
    ))
}

async fn post(app: &Router, path: &str, password: &str, browser: bool, status: u16) -> HeaderMap {
    let mut request =
        Request::post(format!("/api/auth/{path}")).header("content-type", "application/json");
    if browser {
        request = request.header("origin", "http://127.0.0.1:58081");
    }
    let body = json!({"email": EMAIL, "password": password});
    let result = app
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    assert_eq!(result.status(), status);
    result.into_parts().0.headers
}

async fn sessions(app: &Router, password: &str) -> HeaderMap {
    let web = post(app, "sign-in/email", password, true, 200).await;
    let app = post(app, "sign-in/email", password, false, 200).await;
    let mut headers = HeaderMap::new();
    headers.insert(
        COOKIE,
        web.get_all(SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|v| v.contains("better-auth.session_token="))
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .parse()
            .unwrap(),
    );
    headers.insert(
        AUTHORIZATION,
        format!("Bearer {}", app["set-auth-token"].to_str().unwrap())
            .parse()
            .unwrap(),
    );
    headers
}

async fn check(auth: &Identity, headers: &HeaderMap, active: bool) {
    assert_eq!(auth.web_session(headers).await.unwrap().is_some(), active);
    assert_eq!(auth.app_session(headers).await.unwrap().is_some(), active);
}

#[tokio::test]
#[ignore = "requires PostgreSQL 16 initdb and pg_ctl on PATH"]
async fn operator_lifecycle() {
    let db = Cluster::new();
    let owner = PgPool::connect(&db.url("postgres")).await.unwrap();
    let grants = include_str!("../../grants/auth.sql");
    sqlx::raw_sql(grants).execute(&owner).await.unwrap();
    sqlx::query("CREATE ROLE cli_auth LOGIN IN ROLE kamille_auth_service")
        .execute(&owner)
        .await
        .unwrap();
    let restricted = PgPool::connect(&db.url("cli_auth")).await.unwrap();
    let auth = Identity::new(restricted.clone(), SECRET.as_bytes(), CookieName::LocalHttp).unwrap();
    assert!(
        auth.available(std::time::Instant::now() + std::time::Duration::from_secs(3))
            .await
    );
    let app = auth_routes(
        Identity::new(restricted.clone(), SECRET.as_bytes(), CookieName::LocalHttp).unwrap(),
    );
    assert!(
        sqlx::query("UPDATE kamille_auth.registration SET is_open=true")
            .execute(&restricted)
            .await
            .is_err()
    );
    assert!(auth.registration_open().await.unwrap());
    assert!(
        db.cli(&["registrations", "status"], "", true, true)
            .starts_with("closed")
    );
    db.cli(&["registrations", "close"], "", false, true);
    db.cli(&["registrations", "open"], "", true, false);
    sqlx::raw_sql(grants).execute(&owner).await.unwrap();
    assert!(!auth.registration_open().await.unwrap());
    for step in ["send", "verify", "finish"] {
        post(&app, &format!("sign-up/code/{step}"), "", true, 403).await;
    }
    let create = ["users", "create", EMAIL, "person", "Test", "Person"];
    db.cli(&create, ORIGINAL, true, true);
    db.cli(&create, ORIGINAL, false, false);
    assert!(
        db.cli(&["users", "list"], "", false, true)
            .contains("person\tenabled")
    );
    let first = sessions(&app, ORIGINAL).await;
    check(&auth, &first, true).await;

    // Live sessions and hashes must also be invisible before revocation.
    sqlx::raw_sql(
        r#"
        UPDATE public."user" SET disabled_at=now();
        INSERT INTO public.verification (id,identifier,value,expires_at,created_at,updated_at)
            SELECT 'fixture','reset-password:fixture',id,now()+interval '1 hour',now(),now()
            FROM public."user";
        INSERT INTO public.muse_connector_tokens (user_id,token_hash,created_at)
            SELECT id,'fixture',now() FROM public."user";
    "#,
    )
    .execute(&owner)
    .await
    .unwrap();
    check(&auth, &first, false).await;
    assert!(
        !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM kamille_auth.passwords)")
            .fetch_one(&restricted)
            .await
            .unwrap()
    );

    sqlx::query(r#"UPDATE public."user" SET disabled_at=NULL"#)
        .execute(&owner)
        .await
        .unwrap();
    check(&auth, &first, true).await;
    db.cli(&["users", "disable", EMAIL], "", false, true);
    check(&auth, &first, false).await;
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT
        NOT EXISTS (SELECT 1 FROM public.session)
        AND NOT EXISTS (SELECT 1 FROM public.verification WHERE id='fixture')
        AND NOT EXISTS (SELECT 1 FROM public.muse_connector_tokens WHERE revoked_at IS NULL)"
        )
        .fetch_one(&owner)
        .await
        .unwrap()
    );
    post(&app, "sign-in/email", ORIGINAL, true, 401).await;
    post(&app, "sign-in/email", ORIGINAL, false, 401).await;
    db.cli(&["users", "enable", EMAIL], "", false, true);
    check(&auth, &first, false).await;
    let second = sessions(&app, ORIGINAL).await;
    db.cli(&["users", "reset-password", EMAIL], NEW, false, true);
    check(&auth, &second, false).await;
    post(&app, "sign-in/email", ORIGINAL, false, 401).await;
    check(&auth, &sessions(&app, NEW).await, true).await;
    db.cli(&["registrations", "open"], "", false, true);
    assert!(auth.registration_open().await.unwrap());
}
