//! Confirmation, password and bearer stay in this process. Only native identity
//! can create a one-time erasure bound to this exact session and user.
use super::super::bootstrap::Account;
use super::*;
use axum::http::HeaderMap;
use chrono::{DateTime, Utc};
use kamille_api::identity::{CheckError, ERASURE_UNFINISHED, ErasureOutcome, Identity};

fn confirmation(me: &Value) -> Option<(&str, bool)> {
    match me["username"].as_str().filter(|s| !s.is_empty()) {
        Some(name) => Some((name, true)),
        None => me["email"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|email| (email, false)),
    }
}

pub(super) async fn info(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Account(me)): Extension<Account>,
    Extension(session): Extension<AppSession>,
) -> Result<Response, ApiError> {
    let Some((expected, _)) = confirmation(&me) else {
        return Ok(unavailable());
    };
    let Some(until) = session
        .signed_in_at()
        .checked_add(900_000)
        .and_then(DateTime::from_timestamp_millis)
    else {
        return Ok(unavailable());
    };
    let row = sqlx::query_as::<_, crate::deletion_status::Status>(
        "SELECT has_password, providers, last_admin FROM public.kamille_api_deletion_status WHERE user_id=$1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::mobile(e).repeat(Repeat::Safe))?;
    let Some(row) = row else {
        return Ok(Contract::App.error(StatusCode::UNAUTHORIZED));
    };
    Ok(
        match row.body(expected, me["accountType"] == "admin", until, Utc::now()) {
            Some(body) => Json(body).into_response(),
            None => unavailable(),
        },
    )
}

fn credentials(fields: &Map<String, Value>) -> Result<(&str, &str), Response> {
    let Some(name) = fields
        .get("confirmText")
        .and_then(Value::as_str)
        .filter(|s| s.encode_utf16().count() <= 200)
    else {
        return Err(invalid(
            true,
            "confirmText",
            "Send the confirmation text shown.",
        ));
    };
    let password = match fields.get("password") {
        None => "",
        Some(Value::String(s)) if s.encode_utf16().count() <= 1024 => s.as_str(),
        _ => return Err(invalid(true, "password", "Enter your password.")),
    };
    Ok((name, password))
}

fn confirmed<'a>(me: &'a Value, name: &str) -> Result<&'a str, Response> {
    let (expected, username) = confirmation(me).ok_or_else(unavailable)?;
    let typed = js_trim(name);
    if typed.strip_prefix('@').unwrap_or(typed).to_lowercase() != expected.to_lowercase() {
        return Err(invalid(
            true,
            "confirmText",
            if username {
                "Type your username exactly as shown to confirm."
            } else {
                "Type your email address exactly as shown to confirm."
            },
        ));
    }
    Ok(expected)
}

pub(super) async fn erase(
    Extension(identity): Extension<Arc<Identity>>,
    Extension(limits): Extension<Arc<Limits>>,
    Extension(user): Extension<User>,
    Extension(session): Extension<AppSession>,
    Extension(Account(me)): Extension<Account>,
    headers: HeaderMap,
    input: AppInput<false, true>,
) -> Response {
    let (name, password) = match credentials(&input.fields) {
        Ok(pair) => pair,
        Err(response) => return response,
    };
    if let Some(wait) = limits.hit(Bucket::Erasure(user.id.clone())) {
        return Contract::App.limited(wait);
    }
    let expected = match confirmed(&me, name) {
        Ok(expected) => expected,
        Err(response) => return response,
    };
    answer(
        identity
            .erase_app_self(&headers, &user.id, session.id(), expected, password)
            .await,
    )
}

fn answer(outcome: Result<ErasureOutcome, CheckError>) -> Response {
    match outcome {
        Ok(ErasureOutcome::Deleted) => StatusCode::NO_CONTENT.into_response(),
        Ok(ErasureOutcome::PasswordRequired) => invalid(true, "password", "Enter your password."),
        Ok(ErasureOutcome::WrongPassword) => problem(
            StatusCode::FORBIDDEN,
            "wrong_password",
            "That password is not right.",
        ),
        Ok(ErasureOutcome::RateLimited(wait)) => Contract::App.limited(wait as u64),
        Ok(ErasureOutcome::Expired) => problem(
            StatusCode::FORBIDDEN,
            "recent_sign_in_required",
            "Sign in again to confirm it is you, then delete your account.",
        ),
        Ok(ErasureOutcome::LastAdmin) => problem(
            StatusCode::CONFLICT,
            "last_admin",
            "You are the only administrator. Make someone else an administrator before deleting this account.",
        ),
        Ok(ErasureOutcome::Failed) => problem(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Your account was not deleted. Your connected services and AI connectors may already be disconnected. Try again, or write to us.",
        ),
        Ok(ErasureOutcome::Running) => {
            problem(StatusCode::CONFLICT, "in_progress", ERASURE_UNFINISHED)
        }
        Ok(ErasureOutcome::Unclear) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "We could not confirm that your account was deleted. Your connected services and AI connectors may already be disconnected. Try again in a moment.",
        ),
        // The deletion has not begun.
        Err(CheckError::Busy) => Contract::App.busy(Repeat::Safe),
        Err(CheckError::Unauthorized) => Contract::App.error(StatusCode::UNAUTHORIZED),
        Err(_) => unavailable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header;

    fn proof<'a>(
        me: &'a Value,
        fields: &'a Map<String, Value>,
    ) -> Result<(&'a str, &'a str), Response> {
        let (name, password) = credentials(fields)?;
        Ok((confirmed(me, name)?, password))
    }

    #[test]
    fn confirms_the_authenticated_name_or_email_and_keeps_password_whitespace() {
        let me = json!({"username":"Sam","email":"s@example.com"});
        let input = json!({"confirmText":" @sAM ","password":"  test ","userId":"other","sessionId":"other"});
        assert_eq!(
            proof(&me, input.as_object().unwrap()).unwrap(),
            ("Sam", "  test ")
        );
        let email = json!({"confirmText":"S@example.com"});
        assert!(proof(&me, email.as_object().unwrap()).is_err());
        assert_eq!(
            proof(
                &json!({"username":null,"email":"s@example.com"}),
                email.as_object().unwrap()
            )
            .unwrap(),
            ("s@example.com", "")
        );
        for bad in [
            json!({"confirmUsername":"Sam"}),
            json!({"confirmText":"@@Sam"}),
            json!({"confirmText":"Sam","password":null}),
            json!({"confirmText":"Sam","password":"😀".repeat(513)}),
        ] {
            assert_eq!(
                proof(&me, bad.as_object().unwrap()).unwrap_err().status(),
                422
            );
        }
    }

    #[tokio::test]
    async fn app_never_clears_a_browser_cookie_or_echoes_a_proof() {
        let ok = answer(Ok(ErasureOutcome::Deleted));
        assert_eq!(ok.status(), 204);
        assert!(!ok.headers().contains_key(header::SET_COOKIE));
        assert!(
            axum::body::to_bytes(ok.into_body(), 1)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            answer(Err(CheckError::Unauthorized)).headers()[header::WWW_AUTHENTICATE],
            "Bearer"
        );
        let busy = answer(Err(CheckError::Busy));
        assert_eq!(busy.status(), 503);
        assert_eq!(busy.headers()[header::RETRY_AFTER], "5");
        assert_eq!(
            answer(Ok(ErasureOutcome::RateLimited(5))).headers()[header::RETRY_AFTER],
            "5"
        );
        for (outcome, status, code) in [
            (ErasureOutcome::PasswordRequired, 422, "invalid_request"),
            (ErasureOutcome::WrongPassword, 403, "wrong_password"),
            (ErasureOutcome::Expired, 403, "recent_sign_in_required"),
            (ErasureOutcome::LastAdmin, 409, "last_admin"),
            (ErasureOutcome::Failed, 500, "internal_error"),
            (ErasureOutcome::Running, 409, "in_progress"),
            (ErasureOutcome::Unclear, 503, "unavailable"),
        ] {
            let response = answer(Ok(outcome));
            assert_eq!(response.status(), status);
            assert!(!response.headers().contains_key(header::RETRY_AFTER));
            let bytes = axum::body::to_bytes(response.into_body(), 2048)
                .await
                .unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["error"]["code"], code);
        }
    }
}
