//! Runs only against the disposable parity cluster, through the restricted
//! auth login. Every test has its own slots, so they can run side by side.
//! Nothing here depends on how fast a hash is: a wait for a slot ends when the
//! test says so, and a window in which requests count stays open.
use super::*;
use crate::identity::{CookieName, Router, operator, random_token};
use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, Request, header},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{net::Ipv6Addr, sync::atomic::Ordering::SeqCst, time::Instant};
use tower::ServiceExt;

const ORIGIN: &str = "http://127.0.0.1:58081";
const PASSWORD: &str = "SyntheticPassword883";
const SIGN_IN: &str = "sign-in/email";

#[derive(Clone)]
struct Service {
    auth: Arc<Identity>,
    app: Router,
    slots: &'static HashSlots,
    pool: PgPool,
    name: String,
    email: String,
}

impl Service {
    async fn start() -> Self {
        let password = std::env::var("AUTH_PARITY_DB_PASSWORD").unwrap();
        let port = std::env::var("PARITY_DB_PORT").unwrap();
        assert!(password.len() == 48 && password.bytes().all(|b| b.is_ascii_hexdigit()));
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(3)
            .connect(&format!(
                "postgresql://kamille_parity_auth:{password}@127.0.0.1:{port}/kamille_api_test"
            ))
            .await
            .unwrap();
        let secret = std::env::var("AUTH_PARITY_SECRET").unwrap();
        let slots = HashSlots::by_hand();
        let identity = || {
            let mut auth =
                Identity::new(pool.clone(), secret.as_bytes(), CookieName::LocalHttp).unwrap();
            auth.hash_slots = slots;
            auth
        };
        let auth = Arc::new(identity());
        let name = format!("queue-{}", &random_token()[..12]);
        let email = format!("{name}@example.test");
        operator::create(&auth, &email, &name, "Queue", "Parity", PASSWORD)
            .await
            .unwrap();
        Self {
            auth,
            // Without the peer address layer, so a request can name its own address.
            app: Arc::new(identity()).auth_routes(),
            slots,
            pool,
            name,
            email,
        }
    }

    async fn send(
        &self,
        path: &str,
        ip: &str,
        cookie: &str,
        body: Value,
    ) -> (u16, HeaderMap, Value) {
        let mut request = Request::post(format!("/api/auth/{path}"))
            .header("x-kamille-client-ip", ip)
            .header("content-type", "application/json");
        if !cookie.is_empty() {
            request = request.header("cookie", cookie).header("origin", ORIGIN);
        }
        let request = request.body(Body::from(body.to_string())).unwrap();
        let response = unhurried(self.app.clone().oneshot(request)).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 65536).await.unwrap();
        let body = serde_json::from_slice(&bytes).unwrap();
        (parts.status.as_u16(), parts.headers, body)
    }
    async fn post(&self, path: &str, ip: &str, body: Value) -> (u16, Value) {
        let (status, _, body) = self.send(path, ip, "", body).await;
        (status, body)
    }

    async fn sign_in(&self, ip: &str, password: &str) -> (u16, Value) {
        self.post(SIGN_IN, ip, json!({"email":self.email,"password":password}))
            .await
    }

    /// The cookie of a new browser session.
    async fn session(&self, ip: &str) -> String {
        let body = json!({"email":self.email,"password":PASSWORD});
        let (status, headers, _) = self.send(SIGN_IN, ip, "unrelated=1", body).await;
        assert_eq!(status, 200);
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next())
            .rfind(|v| v.starts_with("better-auth.session_token="))
            .unwrap()
            .to_owned()
    }

    /// Stores a link or proof as the mail flows do, and returns its token.
    async fn proof(&self, prefix: &str, value: &str) -> String {
        let token = random_token();
        sqlx::query(
            "INSERT INTO public.verification(id,identifier,value,expires_at,created_at,updated_at)
             VALUES($1,$2,$3,timezone('utc',now())+interval '10 minutes',
                    timezone('utc',now()),timezone('utc',now()))",
        )
        .bind(random_token())
        .bind(format!("{prefix}{}", hex::encode(Sha256::digest(&token))))
        .bind(value)
        .execute(&self.pool)
        .await
        .unwrap();
        token
    }
    async fn reset_link(&self) -> String {
        let user: String = sqlx::query_scalar("SELECT id FROM public.\"user\" WHERE email=$1")
            .bind(&self.email)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        self.proof("reset-password:sha256:", &user).await
    }
    async fn reset(&self, token: &str, password: &str) -> (u16, Value) {
        let body = json!({"token":token,"newPassword":password});
        self.post("reset-password", &network(), body).await
    }
    async fn finish(&self, proof: &str, username: &str) -> (u16, Value) {
        let cookie = format!("better-auth.sign_up_proof={proof}");
        let body = json!({"firstName":"Queue","lastName":"Parity",
            "username":username,"password":PASSWORD});
        let (status, _, body) = self
            .send("sign-up/code/finish", &network(), &cookie, body)
            .await;
        (status, body)
    }
    fn hashes(&self) -> usize {
        self.slots.hashes.load(SeqCst)
    }

    /// Opens an empty window for an hour, before the first request that counts in it.
    async fn open_window(&self, bucket: &str, network: &str) {
        sqlx::query(
            "INSERT INTO public.verification(id,identifier,value,expires_at,created_at,updated_at)
             VALUES($1,'auth-ip','0',timezone('utc',now())+interval '1 hour',
                    timezone('utc',now()),timezone('utc',now()))
             ON CONFLICT (id) DO UPDATE SET value=excluded.value,expires_at=excluded.expires_at",
        )
        .bind(self.auth.window_key(bucket, network))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// Opens every window of these sites.
    async fn open_sites(&self, sites: [u16; 2]) {
        for site in sites {
            // How the server names the networks that it counts together.
            let ip = Ipv6Addr::new(0x2001, 0xdb8, site, 0, 0, 0, 0, 0);
            for bucket in [
                "known-sign-in",
                "/api/auth/sign-in/email",
                "/api/auth/reset-password",
            ] {
                self.open_window(bucket, &format!("{ip}/48")).await;
            }
        }
    }

    /// Signs in from all these networks at once. When everybody has an answer or
    /// is in the line of strangers, the wait is over for those in line.
    async fn sign_in_from(&self, email: &str, ips: Vec<String>) -> Vec<u16> {
        let all = ips.len();
        let mut requests = tokio::task::JoinSet::new();
        for ip in ips {
            let (service, email) = (self.clone(), email.to_owned());
            requests.spawn(async move {
                let body = json!({"email":email,"password":PASSWORD});
                service.post(SIGN_IN, &ip, body).await.0
            });
        }
        let mut statuses = Vec::new();
        unhurried(async {
            loop {
                while let Some(answer) = requests.try_join_next() {
                    statuses.push(answer.unwrap());
                }
                if statuses.len() + self.slots.strangers_in_line() == all {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        self.slots.end_wait();
        statuses.extend(requests.join_all().await);
        statuses.sort_unstable();
        statuses
    }
}

/// Two sites that no other test of this run uses. There are few of them, so two
/// random ones would sometimes be the same.
fn sites(test: u16) -> [u16; 2] {
    static FIRST: std::sync::LazyLock<u16> = std::sync::LazyLock::new(rand::random);
    [0, 1].map(|n| FIRST.wrapping_add(2 * test + n))
}

fn network() -> String {
    let [a, b, c, ..] = rand::random::<[u8; 16]>();
    format!("10.{a}.{b}.{c}")
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn sign_ins_wait_for_a_slot() {
    let service = Service::start().await;
    let ips = [network(), network(), network()];
    let (a, b, c) = tokio::join!(
        service.sign_in(&ips[0], PASSWORD),
        service.sign_in(&ips[1], PASSWORD),
        service.sign_in(&ips[2], PASSWORD),
    );
    assert_eq!([a.0, b.0, c.0], [200; 3]);

    // A network this account signed in from is served while the open slot is
    // taken, without a wait that has to end.
    let taken = service.slots.take(Caller::Stranger).await.unwrap();
    assert_eq!(service.sign_in(&ips[0], PASSWORD).await.0, 200);
    // Another one is refused after the real wait, whoever it asks for.
    service.slots.by_hand.store(false, SeqCst);
    let elsewhere = [network(), network()];
    let missing = json!({"email":format!("no-{}", service.email),"password":PASSWORD});
    let start = Instant::now();
    let (existing, missing) = tokio::join!(
        service.sign_in(&elsewhere[0], PASSWORD),
        service.post(SIGN_IN, &elsewhere[1], missing),
    );
    assert!(start.elapsed() >= LONGEST_WAIT);
    assert_eq!(existing.0, 503);
    assert_eq!(existing.1["code"], "AUTH_UNAVAILABLE");
    assert_eq!(existing, missing);
    service.slots.by_hand.store(true, SeqCst);
    drop(taken);
    assert_eq!(service.sign_in(&elsewhere[0], PASSWORD).await.0, 200);
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn only_checked_passwords_count() {
    let service = Service::start().await;
    let taken = service.slots.take(Caller::Stranger).await.unwrap();
    // More than the tries an account has before its first wait.
    let ips = (0..10).map(|_| network()).collect();
    let refused = service.sign_in_from(&service.email, ips).await;
    assert_eq!(refused, [503; 10]);
    drop(taken);
    let ips = [network(), network(), network()];
    for ip in [0, 0, 0, 1, 1].map(|i: usize| &ips[i]) {
        let (status, _) = service.sign_in(ip, "not the password").await;
        assert_eq!(status, 401);
    }
    // That started a wait of five seconds. Make it an hour longer.
    let hour = 3600;
    let until: i64 = sqlx::query_scalar(
        "UPDATE public.verification SET value=jsonb_set(value::jsonb,'{until}',
           to_jsonb((value::jsonb->>'until')::bigint+1000*$2::bigint))::text
         WHERE id=$1 RETURNING (value::jsonb->>'until')::bigint",
    )
    .bind(service.auth.try_key("email", &service.email))
    .bind(hour)
    .fetch_one(&service.pool)
    .await
    .unwrap();
    assert!(until > 1000 * hour, "no wait was running");
    // A running wait is told at once, and needs no slot.
    let _open = service.slots.take(Caller::Stranger).await.unwrap();
    let (status, body) = service.sign_in(&ips[2], PASSWORD).await;
    assert_eq!(status, 429);
    assert_eq!(body["code"], "TOO_MANY_WRONG_PASSWORDS");
    let seconds = body["retryAfter"].as_i64().unwrap();
    assert!((1..=hour + 5).contains(&seconds), "{seconds}");
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn a_try_counts_before_its_hash_starts() {
    let service = Service::start().await;
    assert_eq!(service.sign_in(&network(), "wrong").await.0, 401);
    let before = service.hashes();
    // Hold the count of this account, and wait until a sign-in needs it.
    let mut held = service.pool.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar(
        "SELECT pg_backend_pid() FROM public.verification WHERE id=$1 FOR UPDATE",
    )
    .bind(service.auth.try_key("email", &service.email))
    .fetch_one(&mut *held)
    .await
    .unwrap();
    let request = tokio::spawn({
        let service = service.clone();
        async move { service.sign_in(&network(), "wrong").await.0 }
    });
    unhurried(async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE $1=ANY(pg_blocking_pids(pid)))",
        )
        .bind(pid)
        .fetch_one(&service.pool)
        .await
        .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert_eq!(service.hashes(), before);
    held.rollback().await.unwrap();
    assert_eq!(request.await.unwrap(), 401);
    assert_eq!(service.hashes(), before + 1);
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn sessions_and_proofs_use_the_kept_slot() {
    let service = Service::start().await;
    let home = network();
    let session = service.session(&home).await;
    let link = service.reset_link().await;
    let email = json!({"email":format!("new-{}", service.email)}).to_string();
    let proof = service.proof("sign-up-proof:", &email).await;
    let _open = service.slots.take(Caller::Stranger).await.unwrap();

    // Deletion: a wrong password shows that it was checked.
    let headers = HeaderMap::from_iter([(header::COOKIE, session.parse().unwrap())]);
    let current = service.auth.web_session(&headers).await.unwrap().unwrap();
    let before = service.hashes();
    let outcome = unhurried(service.auth.erase_self(
        headers,
        &current.user_id,
        &current.session_id,
        &service.name,
        "wrong",
    ))
    .await
    .unwrap();
    assert_eq!(outcome.status(), 403);
    assert_eq!(service.hashes(), before + 1);

    let changed = "ChangedPassword884";
    let body = json!({"currentPassword":PASSWORD,"newPassword":changed});
    let (status, _, _) = service.send("change-password", &home, &session, body).await;
    assert_eq!(status, 200);
    // That ended the first link, like any other password change.
    assert_eq!(service.reset(&link, PASSWORD).await.0, 400);
    let link = service.reset_link().await;
    assert_eq!(service.reset(&link, PASSWORD).await.0, 200);
    let name = format!("new-{}", service.name);
    assert_eq!(service.finish(&proof, &name).await.0, 200);
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn a_link_or_proof_allows_a_few_passwords() {
    let service = Service::start().await;
    let link = service.reset_link().await;
    for _ in 0..5 {
        let (status, body) = service.reset(&link, PASSWORD).await;
        assert_eq!((status, &body["code"]), (400, &json!("PASSWORD_REUSED")));
    }
    let before = service.hashes();
    for _ in 0..2 {
        let (status, body) = service.reset(&link, "AnotherPassword885").await;
        assert_eq!((status, &body["code"]), (400, &json!("INVALID_TOKEN")));
    }
    // Another link still works.
    let next = service.reset_link().await;
    assert_eq!(service.hashes(), before);
    assert_eq!(service.reset(&next, "AnotherPassword885").await.0, 200);

    // A username that is taken needs no hash and leaves the proof as it is.
    let email = json!({"email":format!("new-{}", service.email)}).to_string();
    let proof = service.proof("sign-up-proof:", &email).await;
    let before = service.hashes();
    for _ in 0..6 {
        let (status, body) = service.finish(&proof, &service.name).await;
        assert_eq!((status, &body["code"]), (400, &json!("USERNAME_TAKEN")));
    }
    assert_eq!(service.hashes(), before);
    let key = format!("sign-up-proof:{}", hex::encode(Sha256::digest(&proof)));
    for _ in 0..5 {
        assert!(service.auth.proof_try(&key).await.unwrap());
    }
    let name = format!("new-{}", service.name);
    let (status, body) = service.finish(&proof, &name).await;
    assert_eq!((status, &body["code"]), (403, &json!("NOT_CONFIRMED")));
    assert_eq!(service.hashes(), before);
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn ipv6_sites_have_their_own_window() {
    let service = Service::start().await;
    let [a, b] = sites(0);
    service.open_sites([a, b]).await;
    let v6 = |site: u16, network: u16| format!("2001:db8:{site:x}:{network:x}::1");
    // A request without a valid link counts too.
    let reset = |ip: String| {
        let service = &service;
        async move { service.post("reset-password", &ip, json!({})).await.0 }
    };
    for network in 0..30 {
        assert_eq!(reset(v6(a, network)).await, 400);
    }
    assert_eq!(reset(v6(a, 30)).await, 429);
    assert_eq!(reset(v6(b, 30)).await, 400);
    // IPv4 networks are counted one by one only.
    let [c, d] = rand::random::<[u8; 2]>();
    for host in 0..40 {
        assert_eq!(reset(format!("10.{c}.{d}.{host}")).await, 400);
    }

    // Sign-in has its own window. A network that the address already signed
    // in from is not held up by its neighbours.
    let home = v6(a, 0xffff);
    assert_eq!(service.sign_in(&home, PASSWORD).await.0, 200);
    let stranger = |network| {
        let body = json!({"email":format!("no-{}", service.email),"password":"x"});
        service.post(SIGN_IN, Box::leak(v6(a, network).into_boxed_str()), body)
    };
    for network in 0..29 {
        assert_ne!(stranger(network).await.1["message"], TOO_MANY);
    }
    let (status, body) = stranger(29).await;
    assert_eq!((status, &body["message"]), (429, &json!(TOO_MANY)));
    assert_eq!(service.sign_in(&home, PASSWORD).await.0, 200);
    assert_eq!(service.sign_in(&v6(a, 30), PASSWORD).await.0, 429);
    assert_eq!(service.sign_in(&v6(b, 30), PASSWORD).await.0, 200);
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn known_sign_ins_share_the_kept_slot() {
    let service = Service::start().await;
    let [a, b] = sites(1);
    service.open_sites([a, b]).await;
    // Written like the server does, or the network would not be known.
    let v6 = |site: u16, network: usize| {
        let ip = Ipv6Addr::new(0x2001, 0xdb8, site, network as u16, 0, 0, 0, 0);
        ip.to_string()
    };
    let known = |email: String, ips: Vec<String>| {
        let service = &service;
        async move {
            let mut tx = service.pool.begin().await.unwrap();
            for ip in &ips {
                service
                    .auth
                    .remember(&mut tx, &email, Some(ip))
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
        }
    };
    // Only the kept slot is free, so a sign-in succeeds only as a known one.
    let _open = service.slots.take(Caller::Stranger).await.unwrap();

    // One address from many networks it knows, all in one site.
    let ips: Vec<_> = (0..35).map(|network| v6(a, network)).collect();
    known(service.email.clone(), ips.clone()).await;
    service.open_window("known-sign-in", &service.email).await;
    let statuses = service.sign_in_from(&service.email, ips).await;
    assert_eq!(statuses, [vec![200; 10], vec![503; 25]].concat());

    // Other addresses still have the kept slot, up to the part of their site.
    let mut others = Vec::new();
    for n in 0..3 {
        let name = format!("{}-{n}", service.name);
        let email = format!("{name}@example.test");
        operator::create(&service.auth, &email, &name, "Queue", "Parity", PASSWORD)
            .await
            .unwrap();
        let ips: Vec<_> = (0..10).map(|k| v6(b, 100 * n + k)).collect();
        known(email.clone(), ips.clone()).await;
        others.push((email, ips));
    }
    for (email, ips) in &others {
        let statuses = service.sign_in_from(email, ips.clone()).await;
        assert_eq!(statuses, [200; 10]);
    }
    let missing = format!("no-{}", service.email);
    known(missing.clone(), vec![v6(b, 999)]).await;
    let statuses = service.sign_in_from(&missing, vec![v6(b, 999)]).await;
    assert_eq!(statuses, [503]);
    // IPv4 has no site, so the same address is only counted by itself there.
    let ip = network();
    known(missing.clone(), vec![ip.clone()]).await;
    assert_eq!(service.sign_in_from(&missing, vec![ip]).await, [401]);
}
const TOO_MANY: &str = "Too many requests. Please try again in 10 seconds.";
