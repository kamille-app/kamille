//! Runs only against the disposable parity cluster, through the restricted
//! auth login. The fixture owner cleans up auth-email-parity+... accounts.
use super::*;
use crate::identity::CookieName;
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

const ORIGIN: &str = "http://127.0.0.1:58081";
const KEY: &str = "email-parity-private-gateway-key-for-local-tests";
static OUTBOX: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());
pub(super) fn record(to: &str, subject: &str, text: &str) {
    if to.starts_with("auth-email-parity+") && to.ends_with("@example.com") {
        OUTBOX
            .lock()
            .unwrap()
            .push((to.to_owned(), subject.to_owned(), text.to_owned()));
    }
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

async fn request(
    app: &Router,
    path: &str,
    cookie: &str,
    body: Option<Value>,
    status: u16,
) -> (HeaderMap, Value) {
    let mut request = Request::builder()
        .uri(format!("/api/auth/{path}"))
        .header("x-kamille-auth-key", KEY)
        .header(header::ORIGIN, ORIGIN);
    if !cookie.is_empty() {
        request = request.header(header::COOKIE, cookie)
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
    let response = app.clone().oneshot(request).await.unwrap();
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

#[tokio::test]
#[ignore = "requires api/parity/ci.sh disposable database"]
async fn inbox_proofs_and_recovery() {
    let password = std::env::var("AUTH_PARITY_DB_PASSWORD").unwrap();
    assert!(password.len() == 48 && password.bytes().all(|b| b.is_ascii_hexdigit()));
    let pool = PgPoolOptions::new()
        .max_connections(3)
        .connect(&format!(
            "postgresql://kamille_parity_auth:{password}@127.0.0.1:55432/kamille_api_test"
        ))
        .await
        .unwrap();
    let secret = std::env::var("AUTH_PARITY_SECRET").unwrap();
    let auth = Identity::new(pool.clone(), secret.as_bytes(), CookieName::LocalHttp).unwrap();
    let app = auth.router(KEY);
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
    let (_, message) = mail(&to, "Reset your Kamille password");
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
    let (_, message) = mail(existing, "Reset your Kamille password");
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
