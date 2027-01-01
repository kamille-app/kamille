//! Runs only against the disposable parity cluster, through the restricted
//! auth login. The fixture owner cleans up auth-email-parity+... accounts.
use super::*;
use crate::identity::{
    CookieName,
    password::{HashSlots, unhurried},
};
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

const ORIGIN: &str = "http://127.0.0.1:58081";
static OUTBOX: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());
pub(super) fn record(to: &str, subject: &str, text: &str) {
    if to.starts_with("auth-email-parity+") && to.ends_with("@example.com") {
        OUTBOX
            .lock()
            .unwrap()
            .push((to.to_owned(), subject.to_owned(), text.to_owned()));
    }
}

pub(super) fn subjects(to: &str) -> Vec<String> {
    let messages = OUTBOX.lock().unwrap();
    messages
        .iter()
        .filter(|(address, ..)| address == to)
        .map(|(_, subject, _)| subject.clone())
        .collect()
}

fn mail(to: &str, fragment: &str) -> (String, String) {
    let mut messages = OUTBOX.lock().unwrap();
    let index = messages
        .iter()
        .position(|(address, subject, _)| address == to && subject.contains(fragment))
        .expect("missing synthetic mail");
    let (_, subject, text) = messages.remove(index);
    (subject, text)
}

fn code(to: &str, fragment: &str) -> String {
    let (subject, _) = mail(to, fragment);
    subject.split_whitespace().next().unwrap().to_owned()
}

// A reset link is sent in the background, after a few queries.
async fn reset_mail(to: &str) -> (String, String) {
    let subject = "Reset your Kamille password";
    let sent = || {
        let messages = OUTBOX.lock().unwrap();
        messages.iter().any(|(a, s, _)| a == to && s == subject)
    };
    unhurried(async {
        while !sent() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    mail(to, subject)
}

// Mail about a sign-in leaves in the background too, but waits for nothing before.
// This runtime has one thread, so letting the others go once is enough.
async fn announced(to: &str) -> Vec<String> {
    tokio::task::yield_now().await;
    let mut messages = OUTBOX.lock().unwrap();
    let (found, rest) = messages.drain(..).partition(|(address, subject, _)| {
        address == to && subject == "New sign-in to your Kamille account"
    });
    *messages = rest;
    found.into_iter().map(|(_, _, text)| text).collect()
}

async fn request(
    app: &Router,
    path: &str,
    cookie: &str,
    body: Option<Value>,
    status: u16,
) -> (HeaderMap, Value) {
    let mut fields = vec![("origin", ORIGIN)];
    if !cookie.is_empty() {
        fields.push(("cookie", cookie));
    }
    request_from(app, path, &fields, body, status).await
}

async fn request_from(
    app: &Router,
    path: &str,
    fields: &[(&str, &str)],
    body: Option<Value>,
    status: u16,
) -> (HeaderMap, Value) {
    let mut request = Request::builder().uri(format!("/api/auth/{path}"));
    for (name, value) in fields {
        request = request.header(*name, *value)
    }
    let request = if let Some(body) = body {
        request
            .method("POST")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    } else {
        request.body(Body::empty()).unwrap()
    };
    let response = unhurried(app.clone().oneshot(request)).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 65536).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    assert_eq!(
        parts.status,
        status,
        "{} response code {}",
        path.split('?').next().unwrap(),
        body["code"]
    );
    (parts.headers, body)
}

fn cookie(headers: &HeaderMap, name: &str) -> String {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|s| s.to_str().ok()?.split(';').next())
        .find(|s| s.starts_with(name))
        .unwrap()
        .to_owned()
}

async fn connect() -> (sqlx::PgPool, Router) {
    let password = std::env::var("AUTH_PARITY_DB_PASSWORD").unwrap();
    let port = std::env::var("PARITY_DB_PORT").unwrap();
    assert!(password.len() == 48 && password.bytes().all(|b| b.is_ascii_hexdigit()));
    let pool = PgPoolOptions::new()
        .max_connections(3)
        .connect(&format!(
            "postgresql://kamille_parity_auth:{password}@127.0.0.1:{port}/kamille_api_test"
        ))
        .await
        .unwrap();
    let secret = std::env::var("AUTH_PARITY_SECRET").unwrap();
    let mut auth = Identity::new(pool.clone(), secret.as_bytes(), CookieName::LocalHttp).unwrap();
    // These tests are not about the wait for a slot.
    auth.hash_slots = HashSlots::by_hand();
    // Without the peer address layer, so a request can name its own address.
    (pool, Arc::new(auth).auth_routes())
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn inbox_proofs_and_recovery() {
    let (pool, app) = connect().await;
    let suffix = &random_token()[..12];
    let from = format!("auth-email-parity+{suffix}@example.com");
    let to = format!("auth-email-parity+new-{suffix}@example.com");
    let send = json!({"email":from});
    request(&app, "sign-up/code/send", "", Some(send.clone()), 200).await;
    let (limited, body) = request(&app, "sign-up/code/send", "", Some(send), 429).await;
    assert_eq!(body["code"], "RATE_LIMITED");
    assert!(limited.contains_key(header::RETRY_AFTER));
    let signup = code(&from, "is your Kamille code");
    let wrong = if signup == "000000" {
        "111111"
    } else {
        "000000"
    };
    let (_, bad) = request(
        &app,
        "sign-up/code/verify",
        "",
        Some(json!({"email":from,"code":wrong})),
        400,
    )
    .await;
    assert_eq!(bad["triesLeft"], 4);
    let verify = json!({"email":from,"code":signup});
    let (headers, _) = request(&app, "sign-up/code/verify", "", Some(verify.clone()), 200).await;
    let proof = cookie(&headers, "better-auth.sign_up_proof=");
    request(&app, "sign-up/code/verify", "", Some(verify), 400).await;
    let original = "SyntheticPassword883";
    let finish = json!({"firstName":"Email","lastName":"Parity","username":format!("mail-{suffix}"),
        "password":original,"email":"forged@example.com"});
    request(&app, "sign-up/code/finish", "", Some(finish.clone()), 403).await;
    let (headers, _) = request(
        &app,
        "sign-up/code/finish",
        &proof,
        Some(finish.clone()),
        200,
    )
    .await;
    let session = cookie(&headers, "better-auth.session_token=");
    request(&app, "sign-up/code/finish", &proof, Some(finish), 403).await;
    let (_, profile) = request(&app, "get-session", &session, None, 200).await;
    assert_eq!(profile["user"]["email"], from);
    assert_eq!(profile["user"]["emailVerified"], true);
    assert_eq!(profile["user"]["accountType"], "free");
    let user = profile["user"]["id"].as_str().unwrap();

    sqlx::query("UPDATE public.\"user\" SET email_verified=false WHERE id=$1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let untrusted = "https://evil.example.test/";
    let verification = json!({"email":from,"callbackURL":untrusted});
    request(
        &app,
        "send-verification-email",
        "",
        Some(verification.clone()),
        401,
    )
    .await;
    request(
        &app,
        "send-verification-email",
        &session,
        Some(verification),
        200,
    )
    .await;
    let (_, message) = mail(&from, "Confirm your Kamille email");
    let path = message.split_once("/api/auth/").unwrap().1;
    assert!(!path.contains("evil"));
    let (headers, _) = request(&app, path, "", None, 303).await;
    assert_eq!(
        headers[header::LOCATION],
        "/dashboard/settings/notifications"
    );
    assert!(!headers.contains_key(header::SET_COOKIE));
    let (headers, _) = request(&app, path, "", None, 303).await;
    assert!(
        headers[header::LOCATION]
            .to_str()
            .unwrap()
            .contains("INVALID_TOKEN")
    );

    let login = json!({"email":from,"password":original});
    let (headers, _) = request(&app, "sign-in/email", "", Some(login), 200).await;
    let other = cookie(&headers, "better-auth.session_token=");
    request(
        &app,
        "change-email/code/send",
        &session,
        Some(json!({"newEmail":to})),
        200,
    )
    .await;
    let current = code(&from, "approve an email change");
    let new = code(&to, "confirm your new Kamille email");
    let wrong = if new == "000000" { "111111" } else { "000000" };
    let (_, bad) = request(
        &app,
        "change-email/code/confirm",
        &session,
        Some(json!({"currentCode":current,"newCode":wrong})),
        400,
    )
    .await;
    assert_eq!(bad["fields"], json!({"current":false,"new":true}));
    let (_, response) = request(
        &app,
        "change-email/code/confirm",
        &session,
        Some(json!({"currentCode":current,"newCode":new,"newEmail":"ignored@example.com"})),
        200,
    )
    .await;
    assert_eq!(response["email"], to);
    assert!(
        request(&app, "get-session", &other, None, 200)
            .await
            .1
            .is_null()
    );
    assert_eq!(
        request(&app, "get-session", &session, None, 200).await.1["user"]["email"],
        to
    );

    let (_, unknown) = request(
        &app,
        "request-password-reset",
        "",
        Some(json!({"email":from})),
        200,
    )
    .await;
    let (_, known) = request(
        &app,
        "request-password-reset",
        "",
        Some(json!({"email":to,"redirectTo":untrusted})),
        200,
    )
    .await;
    assert_eq!(unknown, known);
    let (_, message) = reset_mail(&to).await;
    let path = message.split_once("/api/auth/").unwrap().1;
    assert!(!path.contains("evil"));
    let (headers, _) = request(&app, path, "", None, 303).await;
    let token = headers[header::LOCATION]
        .to_str()
        .unwrap()
        .strip_prefix("/reset-password?token=")
        .unwrap();
    let (_, reused) = request(
        &app,
        "reset-password",
        "",
        Some(json!({"token":token,"newPassword":original})),
        400,
    )
    .await;
    assert_eq!(reused["code"], "PASSWORD_REUSED");
    let reset = json!({"token":token,"newPassword":"NewSyntheticPassword885"});
    request(&app, "reset-password", "", Some(reset.clone()), 200).await;
    request(&app, "reset-password", "", Some(reset), 400).await;
    assert!(
        request(&app, "get-session", &session, None, 200)
            .await
            .1
            .is_null()
    );
    request(
        &app,
        "sign-in/email",
        "",
        Some(json!({"email":to,"password":"NewSyntheticPassword885"})),
        200,
    )
    .await;
    // A legacy provider-only user can set a first password without losing their account.
    let existing = "auth-email-parity+provider@example.com";
    request(
        &app,
        "request-password-reset",
        "",
        Some(json!({"email":existing})),
        200,
    )
    .await;
    let (_, message) = reset_mail(existing).await;
    let path = message.split_once("/api/auth/").unwrap().1;
    let (headers, _) = request(&app, path, "", None, 303).await;
    let token = headers[header::LOCATION]
        .to_str()
        .unwrap()
        .strip_prefix("/reset-password?token=")
        .unwrap();
    let first = "SyntheticNewPassword725";
    request(
        &app,
        "reset-password",
        "",
        Some(json!({"token":token,"newPassword":first})),
        200,
    )
    .await;
    let (_, signed) = request(
        &app,
        "sign-in/email",
        "",
        Some(json!({"email":existing,"password":first})),
        200,
    )
    .await;
    assert_eq!(signed["user"]["id"], "auth-provider");
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM public.account WHERE user_id='auth-provider' AND provider_id IN ('credential','google')").fetch_one(&pool).await.unwrap();
    assert_eq!(count, 2);
    pool.close().await;
}

const PASSWORD: &str = "SyntheticPassword883";

// Returns the cookies of the browser that signed up.
async fn sign_up(app: &Router, email: &str, device: &str) -> (String, String) {
    request(
        app,
        "sign-up/code/send",
        "",
        Some(json!({"email":email})),
        200,
    )
    .await;
    let code = code(email, "is your Kamille code");
    let verify = json!({"email":email,"code":code});
    let (headers, _) = request(app, "sign-up/code/verify", "", Some(verify), 200).await;
    let proof = cookie(&headers, "better-auth.sign_up_proof=");
    let finish = json!({"firstName":"Device","lastName":"Parity","password":PASSWORD,
        "username":format!("device-{}", &random_token()[..12])});
    let jar = format!("{proof}; {device}");
    let (headers, _) = request(app, "sign-up/code/finish", &jar, Some(finish), 200).await;
    (session_cookie(&headers), device_cookie(&headers))
}

fn session_cookie(headers: &HeaderMap) -> String {
    cookie(headers, "better-auth.session_token=")
}

fn device_cookie(headers: &HeaderMap) -> String {
    cookie(headers, "better-auth.known_device=")
}

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn new_devices_are_announced() {
    let (pool, app) = connect().await;
    let suffix = &random_token()[..12];
    let email = format!("auth-email-parity+device-{suffix}@example.com");
    let login = |password: &str| Some(json!({"email":email,"password":password}));
    let browser = async |device: &str| {
        let (headers, _) = request(&app, "sign-in/email", device, login(PASSWORD), 200).await;
        (session_cookie(&headers), device_cookie(&headers))
    };

    // The browser someone signs up in is theirs, and stays so.
    let (session, laptop) = sign_up(&app, &email, "").await;
    assert_eq!(browser(&laptop).await.1, laptop);
    assert!(announced(&email).await.is_empty());

    // A guess says nothing. The right password on another browser does.
    request(&app, "sign-in/email", "", login("not the password"), 401).await;
    assert!(announced(&email).await.is_empty());
    let firefox =
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:146.0) Gecko/20100101 Firefox/146.0";
    let (headers, _) = request_from(
        &app,
        "sign-in/email",
        &[
            ("origin", ORIGIN),
            ("user-agent", firefox),
            ("x-kamille-client-ip", "203.0.113.9"),
        ],
        login(PASSWORD),
        200,
    )
    .await;
    let work = device_cookie(&headers);
    let mail = announced(&email).await;
    assert_eq!(mail.len(), 1);
    assert!(mail[0].contains("Device: Firefox on Windows\nTime: "));
    assert!(mail[0].contains(" UTC\nIP address: 203.0.113.9\n"));
    assert!(mail[0].ends_with(&format!(
        "Change your password: {ORIGIN}/dashboard/settings/account#change-password"
    )));
    browser(&work).await;
    assert!(announced(&email).await.is_empty());

    // The app sends no Origin. Without an ID it can't be told apart.
    let phone = ("x-kamille-device", "5a3cbb0e-7f3e-4a55-9c0e-3f1f2f0c9b11");
    let agent = (
        "user-agent",
        "Kamille/12 CFNetwork/3860.100.1 Darwin/25.1.0",
    );
    for (fields, mails) in [
        (&[agent, phone][..], 1),
        (&[agent, phone], 0),
        (&[agent], 1),
        (&[agent], 1),
    ] {
        let (headers, _) = request_from(&app, "sign-in/email", fields, login(PASSWORD), 200).await;
        assert!(!headers.contains_key(header::SET_COOKIE));
        let sent = announced(&email).await;
        assert_eq!(sent.len(), mails);
        assert!(sent.iter().all(|m| m.contains("Kamille for iPhone")));
    }

    // Nothing stored can be used as the cookie.
    let value = laptop.split_once('=').unwrap().1;
    let user: String = sqlx::query_scalar("SELECT id FROM public.\"user\" WHERE email=$1")
        .bind(&email)
        .fetch_one(&pool)
        .await
        .unwrap();
    let (rows, leaked): (i64, bool) = sqlx::query_as(
        "SELECT count(*),bool_or(strpos(id||identifier||value,$2)>0) FROM public.verification
          WHERE value=$1 AND identifier LIKE 'known-device:%'",
    )
    .bind(&user)
    .bind(value)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((rows, leaked), (4, false));

    // Someone else on the same browser starts their own record.
    let other = format!("auth-email-parity+shared-{suffix}@example.com");
    assert_eq!(sign_up(&app, &other, &laptop).await.1, laptop);
    let shared = Some(json!({"email":other,"password":PASSWORD}));
    request(&app, "sign-in/email", &work, shared, 200).await;
    assert_eq!(announced(&other).await.len(), 1);
    browser(&laptop).await;
    assert!(announced(&email).await.is_empty());

    // Signing the others out makes them new again, and not this one.
    let jar = format!("{session}; {laptop}");
    request(&app, "revoke-other-sessions", &jar, Some(json!({})), 200).await;
    browser(&laptop).await;
    assert!(announced(&email).await.is_empty());
    browser(&work).await;
    assert_eq!(announced(&email).await.len(), 1);

    // An account from before devices were recorded: the first sign-in only
    // starts the record.
    let before = async || {
        sqlx::query(
            "DELETE FROM public.verification WHERE value=$1 AND identifier LIKE 'known-device:%'",
        )
        .bind(&user)
        .execute(&pool)
        .await
        .unwrap()
    };
    before().await;
    let (session, first) = browser("").await;
    assert!(announced(&email).await.is_empty());
    browser("").await;
    assert_eq!(announced(&email).await.len(), 1);

    // A browser that was signed in all along is adopted on its next visit.
    before().await;
    let visit = async |jar: &str| request(&app, "get-session", jar, None, 200).await.0;
    let adopted = device_cookie(&visit(&session).await);
    assert_ne!(adopted, first);
    assert_eq!(device_cookie(&visit(&session).await), adopted);
    let jar = format!("{session}; {adopted}");
    assert!(!visit(&jar).await.contains_key(header::SET_COOKIE));
    browser(&adopted).await;
    assert!(announced(&email).await.is_empty());
    browser(&first).await;
    assert_eq!(announced(&email).await.len(), 1);

    // A new password forgets the rest, and keeps the browser that chose it.
    let jar = format!("{session}; {adopted}");
    let next = "NewSyntheticPassword885";
    let change = json!({"currentPassword":PASSWORD,"newPassword":next});
    let (changed, _) = request(&app, "change-password", &jar, Some(change), 200).await;
    assert!(announced(&email).await.is_empty());
    let (_, notice) = self::mail(&email, "Your Kamille password was changed");
    assert!(notice.contains("If you didn't do this, reset your password"));
    assert!(notice.ends_with(&format!("Sign in: {ORIGIN}")));
    // Without a notice left for today, the change still goes through.
    for _ in 0..10 {
        hit("password-changed", &user, 10, DAY);
    }
    let session = cookie(&changed, "better-auth.session_token=");
    let jar = format!("{session}; {adopted}");
    let (old, next) = (next, "NewSyntheticPassword886");
    let change = json!({"currentPassword":old,"newPassword":next});
    request(&app, "change-password", &jar, Some(change), 200).await;
    assert!(announced(&email).await.is_empty());
    assert!(!subjects(&email).iter().any(|s| s.contains("was changed")));
    for (device, mails) in [(&adopted, 0), (&first, 1)] {
        request(&app, "sign-in/email", device, login(next), 200).await;
        assert_eq!(announced(&email).await.len(), mails);
    }
    let reset = Some(json!({"email":email}));
    request(&app, "request-password-reset", "", reset, 200).await;
    let (_, message) = reset_mail(&email).await;
    let path = message.split_once("/api/auth/reset-password/").unwrap().1;
    let token = path.split('?').next().unwrap();
    let reset = json!({"token":token,"newPassword":PASSWORD});
    let (headers, _) = request(&app, "reset-password", "", Some(reset), 200).await;
    browser(&device_cookie(&headers)).await;
    assert!(announced(&email).await.is_empty());
    browser(&adopted).await;
    assert_eq!(announced(&email).await.len(), 1);
    pool.close().await;
}
