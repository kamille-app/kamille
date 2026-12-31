use super::*;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};

const SETTINGS: &str = "/dashboard/settings/notifications";

fn reset_key(token: &str) -> Option<String> {
    // Better Auth issued 24-character alphanumeric IDs. Never treat an
    // identifier containing a digest as a bearer token.
    match token.len() {
        24 if token.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            Some(format!("reset-password:{token}"))
        }
        64 if token.bytes().all(|b| b.is_ascii_hexdigit()) => {
            Some(format!("reset-password:sha256:{}", digest(token)))
        }
        _ => None,
    }
}

pub(super) async fn request_reset(
    State(auth): State<Arc<Identity>>,
    Json(body): Json<Value>,
) -> Answer {
    let Some(email) = address(field(&body, "email")) else {
        return Ok(bad("INVALID_EMAIL", "Enter a valid email address."));
    };
    // Neither the existence of an account nor a provider failure changes
    // the public answer or how long it takes.
    tokio::spawn(async move {
        if send_reset(&auth, &email).await.is_err() {
            tracing::warn!("Password reset mail failed")
        }
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    Ok(Json(json!({"status":true,"message":"If this email exists in our system, check your email for the reset link"})).into_response())
}

async fn send_reset(auth: &Identity, email: &str) -> Result<(), CheckError> {
    let mut tx = auth.pool.begin().await?;
    let Some(user) = sqlx::query_scalar::<_, String>(
        "SELECT id FROM public.\"user\" WHERE lower(email)=$1 AND disabled_at IS NULL FOR UPDATE",
    )
    .bind(email)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(());
    };
    let scope = if hit("reset", email, 10, DAY).is_none() {
        "reset"
    } else if hit("late-reset", email, 1, HOUR).is_none() {
        "late-reset"
    } else {
        return Ok(());
    };
    // New requests never supersede unexpired links. Anyone can ask for
    // another reset on the owner's behalf.
    let token = random_token();
    let key = reset_key(&token).ok_or(CheckError::Unavailable)?;
    let id = save_link(tx, &key, &user)
        .await
        .inspect_err(|_| refund(scope, email))?;
    let url = format!(
        "{}/api/auth/reset-password/{token}?callbackURL=%2Freset-password",
        crate::origin::api()
    );
    if !mail::send(auth,email,"Reset your Kamille password",
        "Use the link below to choose a new password. It expires in one hour. If you didn't ask for this, ignore this email.",
        Some(("Reset your password",&url))).await {
        refund(scope,email);
        discard(auth,&id).await?;
        return Err(CheckError::Unavailable)
    }
    Ok(())
}

async fn save_link(mut tx: Tx<'_>, key: &str, value: &str) -> Result<String, CheckError> {
    sqlx::query(
        "DELETE FROM public.verification WHERE expires_at<=timezone('utc',now()) AND
        (identifier LIKE 'reset-password:%' OR identifier LIKE 'verify-email:sha256:%')",
    )
    .execute(&mut *tx)
    .await?;
    let id = store(&mut tx, key, value, 3600).await?;
    tx.commit().await?;
    Ok(id)
}

pub(super) async fn reset_callback(
    State(auth): State<Arc<Identity>>,
    Path(token): Path<String>,
) -> Answer {
    let valid = if let Some(key) = reset_key(&token) {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM public.verification WHERE identifier=$1
            AND expires_at>timezone('utc',now()))",
        )
        .bind(key)
        .fetch_one(&auth.pool)
        .await?
    } else {
        false
    };
    let target = if valid {
        format!("/reset-password?token={token}")
    } else {
        "/reset-password?error=INVALID_TOKEN".to_owned()
    };
    Ok(Redirect::to(&target).into_response())
}

fn invalid() -> Response {
    bad("INVALID_TOKEN", "Invalid token")
}

pub(super) async fn reset(
    State(auth): State<Arc<Identity>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    Json(body): Json<Value>,
) -> Answer {
    let Some(key) = body["token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| query.get("token").map(String::as_str))
        .and_then(reset_key)
    else {
        return Ok(invalid());
    };
    let password = body["newPassword"].as_str().unwrap_or_default();
    match password.encode_utf16().count() {
        0..8 => return Ok(bad("PASSWORD_TOO_SHORT", "Password too short")),
        129.. => return Ok(bad("PASSWORD_TOO_LONG", "Password too long")),
        _ => {}
    }
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT v.value,a.password FROM public.verification v
        LEFT JOIN public.account a ON a.user_id=v.value AND a.provider_id='credential'
        WHERE v.identifier=$1 AND v.expires_at>timezone('utc',now())",
    )
    .bind(&key)
    .fetch_optional(&auth.pool)
    .await?;
    let Some((user, previous)) = row else {
        return Ok(invalid());
    };
    let mut slot = auth.hash_slot(Caller::Known).await?;
    if !auth.proof_try(&key).await? {
        return Ok(invalid());
    }
    if let Some(hash) = previous.as_deref().filter(|s| !s.is_empty())
        && slot.verify(password, hash).await?
    {
        return Ok(bad(
            "PASSWORD_REUSED",
            "Choose a password you haven't used before.",
        ));
    }
    let hash = slot.hash(password).await?;
    drop(slot);
    let mut tx = auth.pool.begin().await?;
    let Some(email) = sqlx::query_scalar::<_, String>(
        "SELECT email FROM public.\"user\" WHERE id=$1 AND disabled_at IS NULL FOR UPDATE",
    )
    .bind(&user)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(invalid());
    };
    // A password or email change racing the hash computation revokes all
    // pending links. Only the winner can consume a still-live token.
    let consumed = sqlx::query(
        "DELETE FROM public.verification WHERE identifier=$1 AND value=$2
        AND expires_at>timezone('utc',clock_timestamp())",
    )
    .bind(key)
    .bind(&user)
    .execute(&mut *tx)
    .await?;
    if consumed.rows_affected() != 1 {
        return Ok(invalid());
    }
    let current = sqlx::query_scalar::<_, Option<String>>(
        "SELECT password FROM public.account
        WHERE user_id=$1 AND provider_id='credential' FOR UPDATE",
    )
    .bind(&user)
    .fetch_optional(&mut *tx)
    .await?;
    if current.as_ref().and_then(Option::as_ref) != previous.as_ref() {
        return Ok(invalid());
    }
    if current.is_some() {
        sqlx::query(
            "UPDATE public.account SET password=$2,updated_at=timezone('utc',now())
            WHERE user_id=$1 AND provider_id='credential'",
        )
        .bind(&user)
        .bind(hash)
        .execute(&mut *tx)
        .await?;
    } else {
        add_credential(&mut tx, &user, &hash).await?;
    }
    sqlx::query("UPDATE public.\"user\" SET email_verified=true,updated_at=timezone('utc',now()) WHERE id=$1")
        .bind(&user).execute(&mut *tx).await?;
    auth.revoke_access(&mut tx, &user, &email).await?;
    auth.remember(&mut tx, &email, client_ip(&headers).as_deref())
        .await?;
    // The inbox vouches for this browser, so its next sign-in is not news.
    let mut cookies = HeaderMap::new();
    auth.forget_devices(&mut tx, &user, &headers).await?;
    auth.recognize_device(&mut tx, &user, &headers, !browser(&headers), &mut cookies)
        .await?;
    tx.commit().await?;
    tokio::spawn(async move {
        if !mail::send(&auth,&email,"Your Kamille password was reset",
          "Your Kamille password was changed. Every device has been signed out and Muse connector tokens were revoked. If you didn't do this, reset your password immediately from the sign-in page.",
          Some(("Sign in",&auth.origin))).await {
            tracing::warn!("Password reset notice failed")
        }
    });
    Ok((cookies, Json(json!({"status":true}))).into_response())
}

pub(super) async fn send_verification(
    State(auth): State<Arc<Identity>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Answer {
    let Some(session) = auth.web_session(&headers).await? else {
        return Ok(unauthorized());
    };
    let mut tx = auth.pool.begin().await?;
    let current = lock_current(&mut tx, &session).await?;
    let Some(email) = address(field(&body, "email")).filter(|e| *e == current.to_lowercase())
    else {
        return Ok(bad("EMAIL_MISMATCH", "Email mismatch"));
    };
    if sqlx::query_scalar::<_, bool>("SELECT email_verified FROM public.\"user\" WHERE id=$1")
        .bind(&session.user_id)
        .fetch_one(&mut *tx)
        .await?
    {
        return Ok(bad("EMAIL_ALREADY_VERIFIED", "Email already verified"));
    }
    if hit("verify-link", &email, 10, DAY).is_none() {
        let token = random_token();
        let key = format!("verify-email:sha256:{}", digest(&token));
        let value = json!({"userId":session.user_id,"email":email}).to_string();
        let id = save_link(tx, &key, &value)
            .await
            .inspect_err(|_| refund("verify-link", &email))?;
        let url = format!(
            "{}/api/auth/verify-email?token={token}&callbackURL=%2Fdashboard%2Fsettings%2Fnotifications",
            crate::origin::api()
        );
        if !mail::send(&auth,&email,"Confirm your Kamille email",
            "Confirm this email to receive Kamille summaries and notifications. This link expires in one hour. If you didn't ask for this, ignore this email.",
            Some(("Confirm your email",&url))).await {
            refund("verify-link",&email);
            discard(&auth,&id).await?;
            return Ok(failed())
        }
    }
    Ok(Json(json!({"status":true})).into_response())
}

fn legacy_proof(secret: &[u8], token: &str) -> Option<Value> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    let key = DecodingKey::from_secret(secret).ok()?;
    let claims = decode::<Value>(token, &key, &validation).ok()?.claims;
    // A legacy email-change token is never valid as an inbox confirmation.
    if claims.get("requestType").is_some() || claims.get("updateTo").is_some() {
        return None;
    }
    Some(claims)
}

pub(super) async fn verify(
    State(auth): State<Arc<Identity>>,
    Query(query): Query<HashMap<String, String>>,
) -> Answer {
    let redirect = query.contains_key("callbackURL");
    let refused = || {
        if redirect {
            Redirect::to(&format!("{SETTINGS}?error=INVALID_TOKEN")).into_response()
        } else {
            error(StatusCode::UNAUTHORIZED, "INVALID_TOKEN", "Invalid token")
        }
    };
    let Some(token) = query.get("token") else {
        return Ok(refused());
    };
    let mut tx = auth.pool.begin().await?;
    let proof = if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        sqlx::query_scalar::<_, Value>(
            "DELETE FROM public.verification WHERE identifier=$1 AND
            expires_at>timezone('utc',clock_timestamp()) RETURNING value::jsonb",
        )
        .bind(format!("verify-email:sha256:{}", digest(token)))
        .fetch_optional(&mut *tx)
        .await?
    } else {
        legacy_proof(&auth.secret, token)
    };
    let Some(proof) = proof else {
        return Ok(refused());
    };
    let (Some(user), Some(email)) = (proof["userId"].as_str(), address(field(&proof, "email")))
    else {
        return Ok(refused());
    };
    let updated = sqlx::query(
        "UPDATE public.\"user\" SET email_verified=true,updated_at=timezone('utc',now())
                WHERE id=$1 AND lower(email)=$2",
    )
    .bind(user)
    .bind(email)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Ok(refused());
    }
    tx.commit().await?;
    // Never set a session cookie or accept a caller-supplied redirect.
    Ok(if redirect {
        Redirect::to(SETTINGS).into_response()
    } else {
        Json(json!({"status":true,"user":null})).into_response()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{EncodingKey, Header, encode};

    #[test]
    fn accepts_only_valid_legacy_confirmation_tokens() {
        let secret = b"local-test-key-local-test-key-local-test-key";
        let sign = |claims: &Value| {
            encode(
                &Header::default(),
                claims,
                &EncodingKey::from_secret(secret).unwrap(),
            )
            .unwrap()
        };
        let mut claims = json!({"userId":"fixture","email":"a@example.com","exp":chrono::Utc::now().timestamp()+300});
        assert!(legacy_proof(secret, &sign(&claims)).is_some());
        assert!(legacy_proof(b"wrong-key", &sign(&claims)).is_none());
        for key in ["updateTo", "requestType"] {
            let mut invalid = claims.clone();
            invalid[key] = json!("change-email");
            assert!(legacy_proof(secret, &sign(&invalid)).is_none());
        }
        claims["exp"] = json!(chrono::Utc::now().timestamp() - 1);
        assert!(legacy_proof(secret, &sign(&claims)).is_none());
    }
    // Tokens made with jsonwebtoken 10.4 and a secret used only in these tests.
    #[test]
    fn keeps_accepting_and_refusing_tokens_from_the_previous_library() {
        let secret = b"local-test-key-local-test-key-local-test-key";
        let valid = "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.eyJlbWFpbCI6ImFAZXhhbXBsZS5jb20iLCJleHAiOjQxMDI0NDQ4MDAsImlhdCI6MTcwMDAwMDAwMCwidXNlcklkIjoiZml4dHVyZSJ9.xzdy9gFAw1pUQyK7c9j7EK1J7fK_S3WYb9nZ-65y9o4";
        assert_eq!(
            legacy_proof(secret, valid),
            Some(json!({
                "userId":"fixture","email":"a@example.com",
                "iat":1_700_000_000,"exp":4_102_444_800_i64
            }))
        );
        for (reason, token) in [
            (
                "HS384",
                "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzM4NCJ9.eyJlbWFpbCI6ImFAZXhhbXBsZS5jb20iLCJleHAiOjQxMDI0NDQ4MDAsImlhdCI6MTcwMDAwMDAwMCwidXNlcklkIjoiZml4dHVyZSJ9.gPGNc5DEHnMr8agAXT6U5H7zVob-8LBMrYh5flfm_W71DbipKaUICs17uGQum-Fi",
            ),
            (
                "HS512",
                "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzUxMiJ9.eyJlbWFpbCI6ImFAZXhhbXBsZS5jb20iLCJleHAiOjQxMDI0NDQ4MDAsImlhdCI6MTcwMDAwMDAwMCwidXNlcklkIjoiZml4dHVyZSJ9.rItc5pbitruIoXOdTHISd99Dt_QSTx7GKKsYEDdOr50K12xPHGHivBA72N-Z8ksT1vz0ATwnuGKl3r70ptj14w",
            ),
            (
                "expired",
                "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.eyJlbWFpbCI6ImFAZXhhbXBsZS5jb20iLCJleHAiOjE3MDAwMDM2MDAsImlhdCI6MTcwMDAwMDAwMCwidXNlcklkIjoiZml4dHVyZSJ9.2aBr-XmfuFWRjrrekueumB5-gHr_i9E-pJJUTBKjGJM",
            ),
            (
                "another audience",
                "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.eyJhdWQiOiJvdGhlciIsImVtYWlsIjoiYUBleGFtcGxlLmNvbSIsImV4cCI6NDEwMjQ0NDgwMCwiaWF0IjoxNzAwMDAwMDAwLCJ1c2VySWQiOiJmaXh0dXJlIn0.vQ9UsXuX_Hq5miCDZR08wmHQAfU55jw3tagd9TrVUNg",
            ),
        ] {
            assert_eq!(legacy_proof(secret, token), None, "{reason}");
        }
        // Same claims without a signature, header {"alg":"none"}.
        let claims = valid.split('.').nth(1).unwrap();
        assert_eq!(
            legacy_proof(secret, &format!("eyJhbGciOiJub25lIn0.{claims}.")),
            None
        );
    }
    #[test]
    fn requires_an_expiry_and_ignores_not_before() {
        let secret = b"local-test-key-local-test-key-local-test-key";
        let sign = |claims: &Value| {
            encode(
                &Header::default(),
                claims,
                &EncodingKey::from_secret(secret).unwrap(),
            )
            .unwrap()
        };
        let now = chrono::Utc::now().timestamp();
        assert!(legacy_proof(secret, &sign(&json!({"userId":"fixture"}))).is_none());
        assert!(legacy_proof(secret, &sign(&json!({"exp":now+300,"nbf":now+200}))).is_some());
    }
    #[test]
    fn accepts_old_reset_ids_and_hashes_new_ones() {
        let old = "oldID".repeat(4) + "ABCD";
        assert_eq!(reset_key(&old), Some(format!("reset-password:{old}")));
        let token = random_token();
        let key = reset_key(&token).unwrap();
        assert!(!key.contains(&token));
        assert!(reset_key(key.strip_prefix("reset-password:").unwrap()).is_none());
        assert!(reset_key("invalid?token").is_none());
    }
}
