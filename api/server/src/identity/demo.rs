//! "Try the demo": a visitor looks around in one account that the operator
//! named, and cannot change it. Off unless `KAMILLE_DEMO_ACCOUNT` is set.
//!
//! The session is an ordinary one, but its token begins with `demo_`. Tokens
//! are signed, so a visitor can neither add nor remove that. The outermost
//! layer of the API can therefore tell a demo visit without asking the
//! database, before any handler runs. See `public::demo`.
use super::*;
use axum::extract::State;

const PREFIX: &str = "demo_";
/// A visit ends by itself, and is not renewed.
const HOURS: i32 = 2;
/// Visits at the same time, for the whole installation.
const VISITS: i64 = 500;

/// The demo account must have an address that no mail can reach. That keeps
/// a real person's account from being opened to everybody by mistake, and the
/// mailer already refuses to send anything there.
pub(super) fn account(value: Option<String>) -> Result<Option<String>, &'static str> {
    let Some(value) = value.filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    email::address(&value)
        .filter(|a| email::mail::domain(a).is_some_and(email::mail::reserved))
        .map(Some)
        .ok_or("KAMILLE_DEMO_ACCOUNT must be an address that ends in .invalid, .test or .example")
}

fn off() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "DEMO_UNAVAILABLE",
        "This server has no demo.",
    )
}

impl Identity {
    /// Whether the request comes from a demo visit. The signature is checked,
    /// but not whether the session still exists.
    pub fn is_demo(&self, headers: &HeaderMap) -> bool {
        self.verifier
            .web(headers)
            .is_some_and(|token| token.starts_with(PREFIX))
    }
}

/// Lets the start page know whether to offer the demo.
pub(super) async fn offered(State(auth): State<Arc<Identity>>) -> Json<Value> {
    Json(json!({"available":auth.demo.is_some()}))
}

pub(super) async fn enter(
    State(auth): State<Arc<Identity>>,
    headers: HeaderMap,
) -> Result<Response, CheckError> {
    let Some(address) = auth.demo.as_deref() else {
        return Ok(off());
    };
    // Only a browser gets a demo session. The apps have no use for one.
    if !routes::browser(&headers) {
        return Ok(off());
    }
    let mut tx = auth.pool.begin().await?;
    let user: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM public."user" WHERE lower(email)=$1 AND disabled_at IS NULL AND account_type='free' FOR UPDATE"#,
    )
    .bind(address)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(user) = user else { return Ok(off()) };
    let visits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.session WHERE user_id=$1 AND expires_at>timezone('utc',now())",
    )
    .bind(&user)
    .fetch_one(&mut *tx)
    .await?;
    if visits >= VISITS {
        return Ok(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "DEMO_BUSY",
            "Many people are looking at the demo. Try again later.",
        ));
    }
    let token = format!("{PREFIX}{}", random_token());
    // Unlike a sign-in, this stores nothing about the visitor.
    sqlx::query(
        "INSERT INTO public.session(id,user_id,token,created_at,updated_at,expires_at)
         VALUES(gen_random_uuid()::text,$1,$2,timezone('utc',now()),timezone('utc',now()),
           timezone('utc',now())+make_interval(hours=>$3))",
    )
    .bind(&user)
    .bind(&token)
    .bind(HOURS)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut cookies = HeaderMap::new();
    auth.set_cookie(&mut cookies, &auth.verifier.sign(&token), None)?;
    Ok((cookies, Json(json!({"success":true}))).into_response())
}

#[test]
fn only_an_address_without_a_mailbox_can_be_the_demo() {
    let of = |v: &str| account(Some(v.into()));
    assert_eq!(account(None), Ok(None));
    assert_eq!(of(""), Ok(None));
    assert_eq!(
        of("Demo@Demo.invalid"),
        Ok(Some("demo@demo.invalid".into()))
    );
    for real in [
        "someone@gmail.com",
        "demo@kamille.app",
        "demo",
        "a@notexample.com",
    ] {
        assert!(of(real).is_err(), "{real}");
    }
}
