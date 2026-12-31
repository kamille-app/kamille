//! Runs only against the disposable parity cluster, through the restricted
//! auth login. Every test has its own slots, so they can run side by side.
use super::*;
use crate::identity::{CookieName, Router, operator, random_token};
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use serde_json::{Value, json};
use std::time::Instant;
use tower::ServiceExt;

const KEY: &str = "queue-parity-private-gateway-key-for-local-tests";
const PASSWORD: &str = "SyntheticPassword883";

struct Service {
    app: Router,
    slots: &'static HashSlots,
    email: String,
}

impl Service {
    async fn start() -> Self {
        let password = std::env::var("AUTH_PARITY_DB_PASSWORD").unwrap();
        assert!(password.len() == 48 && password.bytes().all(|b| b.is_ascii_hexdigit()));
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(3)
            .connect(&format!(
                "postgresql://kamille_parity_auth:{password}@127.0.0.1:55432/kamille_api_test"
            ))
            .await
            .unwrap();
        let secret = std::env::var("AUTH_PARITY_SECRET").unwrap();
        let mut auth = Identity::new(pool, secret.as_bytes(), CookieName::LocalHttp).unwrap();
        let slots: &'static HashSlots = Box::leak(Box::new(HashSlots::new()));
        auth.hash_slots = slots;
        let name = format!("queue-{}", &random_token()[..12]);
        let email = format!("{name}@example.test");
        operator::create(&auth, &email, &name, "Queue", "Parity", PASSWORD)
            .await
            .unwrap();
        Self {
            app: auth.router(KEY),
            slots,
            email,
        }
    }

    async fn post(&self, ip: &str, body: Value) -> (u16, Value) {
        let request = Request::post("/api/auth/sign-in/email")
            .header("x-kamille-auth-key", KEY)
            .header("x-kamille-client-ip", ip)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn sign_in(&self, ip: &str, password: &str) -> (u16, Value) {
        self.post(ip, json!({"email":self.email,"password":password}))
            .await
    }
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
    // taken. Another one is refused after the wait, whoever it asks for.
    let taken = service.slots.take(Caller::Stranger).await.unwrap();
    let start = Instant::now();
    assert_eq!(service.sign_in(&ips[0], PASSWORD).await.0, 200);
    assert!(start.elapsed() < LONGEST_WAIT);
    let elsewhere = [network(), network()];
    let missing = json!({"email":"nobody@example.test","password":PASSWORD});
    let start = Instant::now();
    let (existing, missing) = tokio::join!(
        service.sign_in(&elsewhere[0], PASSWORD),
        service.post(&elsewhere[1], missing),
    );
    assert!(start.elapsed() >= LONGEST_WAIT);
    assert_eq!(existing.0, 503);
    assert_eq!(existing.1["code"], "AUTH_UNAVAILABLE");
    assert_eq!(existing, missing);
    drop(taken);
    assert_eq!(service.sign_in(&elsewhere[0], PASSWORD).await.0, 200);
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn only_checked_passwords_count() {
    let service = Service::start().await;
    let taken = service.slots.take(Caller::Stranger).await.unwrap();
    // More than the tries an account has before its first wait.
    let ips: Vec<_> = (0..10).map(|_| network()).collect();
    let mut refused = tokio::task::JoinSet::new();
    for ip in ips {
        let (app, email) = (service.app.clone(), service.email.clone());
        let slots = service.slots;
        refused.spawn(async move {
            let service = Service { app, slots, email };
            service.sign_in(&ip, PASSWORD).await.0
        });
    }
    assert_eq!(refused.join_all().await, [503; 10]);
    drop(taken);
    // Each checked password still counts, before the hash starts.
    let ips = [network(), network(), network()];
    for ip in [0, 0, 0, 1, 1].map(|i: usize| &ips[i]) {
        let (status, _) = service.sign_in(ip, "not the password").await;
        assert_eq!(status, 401);
    }
    // A running wait is told at once, and needs no slot.
    let _open = service.slots.take(Caller::Stranger).await.unwrap();
    let start = Instant::now();
    let (status, body) = service.sign_in(&ips[2], PASSWORD).await;
    assert!(start.elapsed() < LONGEST_WAIT);
    assert_eq!(status, 429);
    assert_eq!(body["code"], "TOO_MANY_WRONG_PASSWORDS");
    assert!((1..=5).contains(&body["retryAfter"].as_i64().unwrap()));
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn ipv6_sites_have_their_own_window() {
    let service = Service::start().await;
    let [a, b] = rand::random::<[u16; 2]>();
    let from = |site: u16, network: u16| {
        // The window counts requests, so a malformed one will do.
        let ip = format!("2001:db8:{site:x}:{network:x}::1");
        let service = &service;
        async move { service.post(&ip, json!({})).await.0 }
    };
    for network in 0..30 {
        assert_eq!(from(a, network).await, 400);
    }
    assert_eq!(from(a, 30).await, 429);
    assert_eq!(from(b ^ u16::from(a == b), 30).await, 400);
}
