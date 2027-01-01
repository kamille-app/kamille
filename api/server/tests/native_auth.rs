//! Native identity contracts against the disposable, restricted auth login.
//! Public router and cross-account checks run in public_api.rs.
use axum::{
    extract::Request,
    http::{
        HeaderMap,
        header::{AUTHORIZATION, COOKIE, SET_COOKIE},
    },
    middleware::{Next, from_fn},
};
use kamille_api::identity::{CheckError, CookieName, Identity};
use reqwest::{Client, redirect::Policy};
use sqlx::postgres::PgPoolOptions;
use std::{
    env,
    net::{IpAddr, Ipv4Addr},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

const ORIGIN: &str = "http://127.0.0.1:58081";
const ID: &str = "auth-parity";
const EMAIL: &str = "auth-parity@example.test";

async fn sign_in(client: &Client, base: &str, browser: bool) -> HeaderMap {
    let mut req = client
        .post(format!("{base}/api/auth/sign-in/email"))
        .header("content-type", "application/json")
        .body(serde_json::json!({"email": EMAIL, "password": "Café parity 42"}).to_string());
    if browser {
        req = req.header("origin", ORIGIN);
    }
    let response = req.send().await.unwrap();
    assert_eq!(response.status(), 200);
    response.headers().clone()
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn existing_credentials() {
    let password = env::var("AUTH_PARITY_DB_PASSWORD").unwrap();
    let port = env::var("PARITY_DB_PORT").unwrap();
    assert_eq!(password.len(), 48);
    assert!(password.bytes().all(|b| b.is_ascii_hexdigit()));
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&format!(
            "postgresql://kamille_parity_auth:{password}@127.0.0.1:{port}/kamille_api_test"
        ))
        .await
        .unwrap();
    let restricted: bool = sqlx::query_scalar(
        "SELECT pg_has_role('kamille_auth_service', 'USAGE')
         AND NOT has_column_privilege('public.session','token','SELECT')
         AND NOT has_column_privilege('public.\"user\"','account_type','UPDATE')
         AND NOT has_column_privilege('public.\"user\"','account_type','INSERT')
         AND NOT has_table_privilege('public.\"user\"','DELETE')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(restricted);
    let secret = env::var("AUTH_PARITY_SECRET").unwrap();
    let auth = Identity::new(pool.clone(), secret.as_bytes(), CookieName::LocalHttp).unwrap();
    use base64::{Engine, engine::general_purpose::STANDARD};
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(b"expiredParityToken");
    let signature = STANDARD.encode(mac.finalize().into_bytes());
    let mut expired = HeaderMap::new();
    expired.insert(
        COOKIE,
        format!("better-auth.session_token=expiredParityToken.{signature}")
            .parse()
            .unwrap(),
    );
    assert!(auth.web_session(&expired).await.unwrap().is_none());
    // The fixture uses composed é. The legacy hash must match decomposed input after NFKC.
    assert_eq!(
        auth.check_password(&EMAIL.to_uppercase(), "Cafe\u{301} parity 42")
            .await
            .unwrap()
            .as_deref(),
        Some(ID)
    );
    assert!(
        auth.check_password(EMAIL, "wrong password")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        auth.check_password("missing@example.test", "Café parity 42")
            .await
            .unwrap()
            .is_none()
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let local = std::net::IpAddr::from([127, 0, 0, 1]);
    let auth = std::sync::Arc::new(auth);
    let router = auth
        .clone()
        .direct_auth_routes()
        .layer(axum::Extension(local));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let browser = sign_in(&client, &base, true).await;
    assert!(!browser.contains_key("set-auth-token"));
    let cookie = browser
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok()?.split(';').next())
        // Browser applies the final Set-Cookie after the legacy partitioned expiry.
        .rfind(|s| s.starts_with("better-auth.session_token="))
        .expect("browser cookie");
    let native = sign_in(&client, &base, false).await;
    let bearer = native
        .get("set-auth-token")
        .expect("app token")
        .to_str()
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(COOKIE, cookie.parse().unwrap());
    headers.insert(AUTHORIZATION, format!("Bearer {bearer}").parse().unwrap());
    let web = auth.web_session(&headers).await.unwrap().unwrap();
    let app = auth.app_session(&headers).await.unwrap().unwrap();
    assert!(web.user_id == ID && app.user_id == ID && web.session_id != app.session_id);

    let mut swapped = HeaderMap::new();
    swapped.insert(
        COOKIE,
        format!("better-auth.session_token={bearer}")
            .parse()
            .unwrap(),
    );
    swapped.insert(
        AUTHORIZATION,
        format!("Bearer {}", cookie.split_once('=').unwrap().1)
            .parse()
            .unwrap(),
    );
    assert!(auth.web_session(&swapped).await.unwrap().is_none());
    assert!(auth.app_session(&swapped).await.unwrap().is_none());

    let sign_out = format!("{base}/api/auth/sign-out");
    let response = client
        .post(&sign_out)
        .header("origin", ORIGIN)
        .header(COOKIE, cookie)
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert!(auth.web_session(&headers).await.unwrap().is_none());
    assert!(auth.app_session(&headers).await.unwrap() == Some(app));
    let response = client
        .post(&sign_out)
        .header(AUTHORIZATION, &headers[AUTHORIZATION])
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert!(auth.app_session(&headers).await.unwrap().is_none());

    exercise_credentials(&client, &pool, &secret).await;
    pool.close().await;
    assert!(matches!(
        auth.web_session(&headers).await,
        Err(CheckError::Unavailable)
    ));
    assert!(matches!(
        auth.check_password(EMAIL, "any").await,
        Err(CheckError::Unavailable)
    ));
    let unavailable = client
        .get(format!("{base}/api/auth/get-session"))
        .header(COOKIE, cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(unavailable.status(), 503);
    assert_eq!(
        unavailable.json::<serde_json::Value>().await.unwrap()["code"],
        "AUTH_UNAVAILABLE"
    );
    server.abort();
}

// The sign-in routes of the API. Each request comes from another address, so
// that the limits per address stay out of these checks.
fn auth_routes(auth: Identity) -> axum::Router {
    static PEER: AtomicU32 = AtomicU32::new(0);
    Arc::new(auth)
        .direct_auth_routes()
        .layer(from_fn(async |mut request: Request, next: Next| {
            let peer = Ipv4Addr::from_bits(
                Ipv4Addr::new(198, 18, 0, 1).to_bits() + PEER.fetch_add(1, Ordering::Relaxed),
            );
            request.extensions_mut().insert(IpAddr::from(peer));
            next.run(request).await
        }))
}

// The password-attempt budget here is independent of the budget per address.
async fn exercise_credentials(client: &Client, pool: &sqlx::PgPool, secret: &str) {
    use serde_json::{Value, json};
    let router =
        auth_routes(Identity::new(pool.clone(), secret.as_bytes(), CookieName::LocalHttp).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let session = format!("{base}/api/auth/get-session");
    let login = format!("{base}/api/auth/sign-in/email");
    for path in [
        "sign-in/social",
        "callback/apple",
        "callback/google",
        "list-users",
    ] {
        let response = client
            .get(format!("{base}/api/auth/{path}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 404);
        assert!(!response.headers().contains_key("location"));
        assert!(!response.headers().contains_key("set-auth-token"));
    }
    let password = "Cafe\u{301} parity 42";
    let signin = || {
        client
            .post(&login)
            .json(&json!({"email":EMAIL,"password":password}))
    };
    assert_eq!(
        signin()
            .header("origin", "https://elsewhere.test")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let response = signin().header("origin", ORIGIN).send().await.unwrap();
    assert_eq!(response.status(), 200);
    assert!(response.headers().get("set-auth-token").is_none());
    let cookie = response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok()?.split(';').next())
        .rfind(|v| v.starts_with("better-auth.session_token="))
        .unwrap()
        .to_owned();
    let web = || client.get(&session).header(COOKIE, &cookie);
    let data: Value = web().send().await.unwrap().json().await.unwrap();
    assert_eq!(data["user"]["id"], ID);
    assert!(data["session"].get("token").is_none());
    sqlx::query("UPDATE public.session SET updated_at=updated_at-interval '2 days',expires_at=expires_at-interval '2 days' WHERE id=$1")
        .bind(data["session"]["id"].as_str().unwrap()).execute(pool).await.unwrap();
    let renewed = web().send().await.unwrap();
    assert!(renewed.headers().contains_key(SET_COOKIE));
    assert_eq!(
        renewed.json::<Value>().await.unwrap()["session"]["createdAt"],
        data["session"]["createdAt"]
    );
    // Without its cookie, a signed-in browser is only told which device it is.
    let again = web().send().await.unwrap();
    assert!(
        again
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .all(|v| v.as_bytes().starts_with(b"better-auth.known_device="))
    );
    let native = signin().send().await.unwrap();
    assert_eq!(native.status(), 200);
    assert!(!native.headers().contains_key(SET_COOKIE));
    let bearer = native.headers()["set-auth-token"].to_str().unwrap();
    let app = || client.get(&session).bearer_auth(bearer);
    assert_eq!(
        app().send().await.unwrap().json::<Value>().await.unwrap()["user"]["id"],
        ID
    );
    let post = |path: &str| {
        client
            .post(format!("{base}/api/auth/{path}"))
            .header("origin", ORIGIN)
            .header(COOKIE, &cookie)
    };
    assert_eq!(
        post("revoke-other-sessions")
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert!(
        app()
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()
            .is_null()
    );
    let new_password = "replacement parity password";
    let changed = post("change-password")
        .json(&json!({
            "currentPassword": password,
            "newPassword": new_password,
            "revokeOtherSessions": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(changed.status(), 200);
    assert!(changed.headers().contains_key(SET_COOKIE));
    assert!(
        web()
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()
            .is_null()
    );
    assert_eq!(signin().send().await.unwrap().status(), 401);
    let replacement = client
        .post(format!("{base}/api/auth/sign-in/email"))
        .header("origin", ORIGIN)
        .json(&json!({"email":EMAIL,"password":new_password}))
        .send()
        .await
        .unwrap();
    assert_eq!(replacement.status(), 200);
    // A successful login resets the wrong-password budget.
    for _ in 0..5 {
        assert_eq!(signin().send().await.unwrap().status(), 401);
    }
    let blocked = signin().send().await.unwrap();
    assert_eq!(blocked.status(), 429);
    assert_eq!(
        blocked.json::<Value>().await.unwrap()["code"],
        "TOO_MANY_WRONG_PASSWORDS"
    );
    server.abort();
    let _ = server.await;
}
