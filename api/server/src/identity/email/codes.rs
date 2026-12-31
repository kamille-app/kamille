use super::*;
use rand::{Rng, rngs::OsRng};
use subtle::ConstantTimeEq;

const SIGNUP: &str = "sign-up";
const CHANGE: &str = "change-email";

fn code() -> String {
    format!("{:06}", OsRng.gen_range(0..1_000_000))
}

fn valid_code(value: &str) -> bool {
    value.len() == 6 && value.bytes().all(|b| b.is_ascii_digit())
}

fn signup_digest(secret: &[u8], email: &str, code: &str) -> String {
    signed(secret, &["sign-up-code", email, code])
}

fn change_digests(
    secret: &[u8],
    user: &str,
    from: &str,
    to: &str,
    current: &str,
    new: &str,
) -> [String; 2] {
    [
        signed(
            secret,
            &["change-email-code", "current", user, from, to, current],
        ),
        signed(secret, &["change-email-code", "new", user, from, to, new]),
    ]
}

fn throttled(client: &str, key: &str, from: Option<&str>, to: &str) -> Option<Response> {
    let (ip, cooldown, hourly) = if from.is_some() {
        ("change-ip", "change-cooldown", "change-hourly")
    } else {
        ("signup-ip", "signup-cooldown", "signup-hourly")
    };
    hit(ip, client, 10, HOUR)
        .or_else(|| hit(cooldown, key, 1, 60))
        .or_else(|| hit(hourly, key, 5, HOUR))
        .or_else(|| from.and_then(|s| hit("codes", &s.to_lowercase(), 10, DAY)))
        .or_else(|| hit("codes", to, 10, DAY))
        .map(limited)
}

async fn taken(tx: &mut Tx<'_>, email: &str) -> Result<bool, CheckError> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM public.\"user\" WHERE lower(email)=$1)")
            .bind(email)
            .fetch_one(&mut **tx)
            .await?,
    )
}

async fn replace(tx: &mut Tx<'_>, key: &str, value: Value) -> Result<String, CheckError> {
    // There is no unique constraint on verification.identifier. Serialize
    // resends even when there is no row yet.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(key)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "DELETE FROM public.verification WHERE identifier=$1 OR
        (expires_at<=timezone('utc',now()) AND (identifier LIKE 'sign-up-code:%'
         OR identifier LIKE 'sign-up-proof:%' OR identifier LIKE 'change-email-code:%'))",
    )
    .bind(key)
    .execute(&mut **tx)
    .await?;
    store(tx, key, &value.to_string(), 600).await
}

pub(super) async fn send_signup(
    State(auth): State<Arc<Identity>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Answer {
    let Some(email) = address(field(&body, "email")) else {
        return Ok(bad("INVALID_EMAIL", "Enter a valid email address."));
    };
    if let Some(response) = throttled(&network(&headers), &email, None, &email) {
        return Ok(response);
    }
    let mut tx = auth.pool.begin().await?;
    let exists = taken(&mut tx, &email).await?;
    let code = code();
    let key = code_identifier(&auth.secret, SIGNUP, &email);
    let id = replace(
        &mut tx,
        &key,
        json!({"d":[signup_digest(&auth.secret,&email,&code)],"t":0}),
    )
    .await?;
    tx.commit().await?;
    let sent = if exists {
        mail::existing(&auth, &email).await
    } else {
        mail::send(&auth,&email,&format!("{code} is your Kamille code"),
            &format!("Use {code} to confirm your email and finish creating your Kamille account. This code expires in 10 minutes. Never share it with anyone. If you didn't request it, ignore this email."),None).await
    };
    if !sent {
        refund("signup-cooldown", &email);
        discard(&auth, &id).await?;
        return Ok(failed());
    }
    Ok(Json(json!({"ok":true,"resendAfter":60})).into_response())
}

pub(super) async fn send_change(
    State(auth): State<Arc<Identity>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Answer {
    let Some(session) = auth.web_session(&headers).await? else {
        return Ok(unauthorized());
    };
    let Some(to) = address(field(&body, "newEmail")) else {
        return Ok(bad("INVALID_EMAIL", "Enter a valid email address."));
    };
    let mut tx = auth.pool.begin().await?;
    let from = lock_current(&mut tx, &session).await?;
    if to == from.to_lowercase() {
        return Ok(bad("SAME_EMAIL", "That's already your email address."));
    }
    let user = &session.user_id;
    if let Some(response) = throttled(&network(&headers), user, Some(&from), &to) {
        return Ok(response);
    }
    let exists = taken(&mut tx, &to).await?;
    let current = code();
    let new = code();
    let key = code_identifier(&auth.secret, CHANGE, user);
    let digests = change_digests(&auth.secret, user, &from, &to, &current, &new);
    let id = replace(
        &mut tx,
        &key,
        json!({"d":digests,"t":0,"x":{"from":from,"to":to}}),
    )
    .await?;
    tx.commit().await?;
    let sent=mail::send(&auth,&from,&format!("{current} is your code to approve an email change"),
        &format!("Use {current} to approve changing your Kamille email to {to}. The code expires in 10 minutes. If you did not request this change, do not share the code and change your password."),None).await
        && if exists {mail::existing(&auth,&to).await} else {
            mail::send(&auth,&to,&format!("{new} is your code to confirm your new Kamille email"),
                &format!("Use {new} to confirm this address for Kamille. The code expires in 10 minutes. If you did not request this, ignore this email."),None).await
        };
    if !sent {
        refund("change-cooldown", user);
        discard(&auth, &id).await?;
        return Ok(failed());
    }
    Ok(Json(json!({"ok":true,"resendAfter":60,"newEmail":to})).into_response())
}

fn expired(change: bool) -> Response {
    bad(
        "CODE_EXPIRED",
        if change {
            "These codes have expired. Send new codes."
        } else {
            "This code has expired. Send a new code."
        },
    )
}
fn exhausted(change: bool) -> Response {
    bad(
        "TOO_MANY_TRIES",
        if change {
            "Too many wrong tries. Send new codes."
        } else {
            "Too many wrong tries. Send a new code."
        },
    )
}

enum Challenge<'a> {
    Signup {
        email: &'a str,
        code: &'a str,
    },
    Change {
        user: &'a str,
        from: &'a str,
        current: &'a str,
        new: &'a str,
    },
}

// Caller must commit on failed guesses too. Success consumes the row in
// the same transaction as the proof or the account change.
async fn check(
    tx: &mut Tx<'_>,
    secret: &[u8],
    challenge: Challenge<'_>,
) -> Result<Result<String, Response>, CheckError> {
    let (flow, key) = match challenge {
        Challenge::Signup { email, .. } => (SIGNUP, email),
        Challenge::Change { user, .. } => (CHANGE, user),
    };
    let change = flow == CHANGE;
    let identifier = code_identifier(secret, flow, key);
    let row: Option<(String, Value)> = sqlx::query_as(
        "SELECT id,value::jsonb FROM public.verification
        WHERE identifier=$1 AND expires_at>timezone('utc',clock_timestamp())
        ORDER BY created_at DESC LIMIT 1 FOR UPDATE",
    )
    .bind(&identifier)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((id, value)) = row else {
        return Ok(Err(expired(change)));
    };
    let tries = value["t"].as_u64().unwrap_or(5);
    if tries >= 5 {
        return Ok(Err(exhausted(change)));
    }
    let matches = |index: usize, expected: &str| {
        value["d"][index]
            .as_str()
            .is_some_and(|digest| bool::from(digest.as_bytes().ct_eq(expected.as_bytes())))
    };
    let (email, wrong_first, wrong_second) = match challenge {
        Challenge::Signup { email, code } => (
            email,
            !matches(0, &signup_digest(secret, email, code)),
            false,
        ),
        Challenge::Change {
            user,
            from,
            current,
            new,
        } => {
            let Some(to) = value["x"]["to"].as_str() else {
                return Ok(Err(expired(true)));
            };
            if value["x"]["from"] != from || address(to).as_deref() != Some(to) {
                return Ok(Err(expired(true)));
            }
            let [a, b] = change_digests(secret, user, from, to, current, new);
            (to, !matches(0, &a), !matches(1, &b))
        }
    };
    if wrong_first || wrong_second {
        sqlx::query("UPDATE public.verification SET value=jsonb_set(value::jsonb,'{t}',to_jsonb($2::bigint))::text,
            updated_at=timezone('utc',now()) WHERE id=$1").bind(id).bind((tries+1) as i64).execute(&mut **tx).await?;
        let left = 4 - tries;
        if left == 0 {
            return Ok(Err(exhausted(change)));
        }
        let prefix = match (change, wrong_first, wrong_second) {
            (false, _, _) => "That code isn't right.",
            (true, true, true) => "Neither code is right.",
            (true, true, false) => "The code for your current email isn't right.",
            _ => "The code for your new email isn't right.",
        };
        let word = if left == 1 { "try" } else { "tries" };
        let mut body = json!({"code":"WRONG_CODE","message":format!("{prefix} {left} {word} left."),"triesLeft":left});
        if change {
            body["fields"] = json!({"current":wrong_first,"new":wrong_second})
        }
        return Ok(Err((StatusCode::BAD_REQUEST, Json(body)).into_response()));
    }
    sqlx::query("DELETE FROM public.verification WHERE identifier=$1")
        .bind(&identifier)
        .execute(&mut **tx)
        .await?;
    Ok(Ok(email.to_owned()))
}

fn proof_name(origin: &str) -> &'static str {
    if origin.starts_with("https://") {
        "__Secure-better-auth.sign_up_proof"
    } else {
        "better-auth.sign_up_proof"
    }
}

fn proof_cookie(origin: &str, token: &str, mut response: Response) -> Response {
    let name = proof_name(origin);
    let secure = if origin.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    let age = if token.is_empty() { 0 } else { 900 };
    let cookie = format!(
        "{name}={token}; Path=/api/auth/sign-up/code; Max-Age={age}; HttpOnly; SameSite=Strict{secure}"
    );
    response.headers_mut().append(
        header::SET_COOKIE,
        cookie.parse().expect("Generated cookie"),
    );
    response
}

fn proof_key(origin: &str, headers: &HeaderMap) -> Option<String> {
    let cookie = proof_name(origin);
    let token = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|h| h.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .find_map(|(k, v)| (k == cookie && !v.is_empty()).then_some(v))?;
    Some(format!("sign-up-proof:{}", digest(token)))
}

pub(super) async fn verify_signup(
    State(auth): State<Arc<Identity>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Answer {
    if let Some(wait) = hit("verify-ip", &network(&headers), 30, 600) {
        return Ok(limited(wait));
    }
    let Some(email) = address(field(&body, "email")) else {
        return Ok(bad("INVALID_EMAIL", "Enter a valid email address."));
    };
    let code = field(&body, "code");
    if !valid_code(code) {
        return Ok(bad("INVALID_CODE", "Enter the 6-digit code."));
    }
    let mut tx = auth.pool.begin().await?;
    if let Err(response) = check(
        &mut tx,
        &auth.secret,
        Challenge::Signup {
            email: &email,
            code,
        },
    )
    .await?
    {
        tx.commit().await?;
        return Ok(response);
    }
    let token = random_token();
    let key = format!("sign-up-proof:{}", digest(&token));
    store(&mut tx, &key, &json!({"email":email}).to_string(), 900).await?;
    tx.commit().await?;
    Ok(proof_cookie(
        &auth.origin,
        &token,
        Json(json!({"ok":true,"email":email})).into_response(),
    ))
}

pub(super) async fn confirm_change(
    State(auth): State<Arc<Identity>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Answer {
    let Some(session) = auth.web_session(&headers).await? else {
        return Ok(unauthorized());
    };
    let user = &session.user_id;
    if let Some(wait) = hit("change-confirm", user, 30, 600) {
        return Ok(limited(wait));
    }
    let current = field(&body, "currentCode");
    let new = field(&body, "newCode");
    if !valid_code(current) || !valid_code(new) {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(
                json!({"code":"INVALID_CODE","message":"Enter both 6-digit codes.",
            "fields":{"current":!valid_code(current),"new":!valid_code(new)}}),
            ),
        )
            .into_response());
    }
    let mut tx = auth.pool.begin().await?;
    let from = lock_current(&mut tx, &session).await?;
    let to = match check(
        &mut tx,
        &auth.secret,
        Challenge::Change {
            user,
            from: &from,
            current,
            new,
        },
    )
    .await?
    {
        Ok(to) => to,
        Err(response) => {
            tx.commit().await?;
            return Ok(response);
        }
    };
    let conflict = || {
        error(
            StatusCode::CONFLICT,
            "EMAIL_TAKEN",
            "That email now belongs to another account.",
        )
    };
    if taken(&mut tx, &to).await? {
        tx.commit().await?;
        return Ok(conflict());
    }
    auth.revoke_others(&mut tx, user, &from, &session.session_id)
        .await?;
    auth.forget_devices(&mut tx, user, &headers).await?;
    if let Err(e)=sqlx::query("UPDATE public.\"user\" SET email=$2,email_verified=true,updated_at=timezone('utc',now()) WHERE id=$1")
        .bind(user).bind(&to).execute(&mut *tx).await {
        if e.as_database_error().is_some_and(|e|e.is_unique_violation()) {return Ok(conflict())}
        return Err(e.into())
    }
    tx.commit().await?;
    if !mail::send(&auth,&from,"Your Kamille email was changed",
        &format!("Your Kamille email changed from {from} to {to}. If this wasn't you, contact Kamille support right away."), None).await {
        tracing::warn!("Email change notice failed");
    }
    Ok(Json(json!({"ok":true,"email":to})).into_response())
}

pub(in crate::identity) struct Signup<'a> {
    first: &'a str,
    last: &'a str,
    username: &'a str,
    pub(in crate::identity) password: &'a str,
}

pub(in crate::identity) fn signup_input(body: &Value) -> Result<Signup<'_>, &'static str> {
    let first = field(body, "firstName");
    let last = field(body, "lastName");
    let username = field(body, "username");
    let password = body["password"].as_str().unwrap_or_default();
    if first.is_empty() {
        return Err("Enter your first name.");
    }
    if last.is_empty() {
        return Err("Enter your last name.");
    }
    if first.encode_utf16().count() > 100 {
        return Err("First name must be at most 100 characters");
    }
    if last.encode_utf16().count() > 100 {
        return Err("Last name must be at most 100 characters");
    }
    if first.contains('\0') || last.contains('\0') {
        return Err("Invalid name");
    }
    if username.is_empty() {
        return Err("Username is required");
    }
    if username.len() < 3 {
        return Err("Username must be at least 3 characters");
    }
    if username.len() > 30 {
        return Err("Username must be at most 30 characters");
    }
    if !username
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
    {
        return Err(
            "Username can only contain lowercase letters, numbers, hyphens, and underscores",
        );
    }
    match password.encode_utf16().count() {
        0 => Err("Enter a password."),
        1..8 => Err("Use at least 8 characters for your password."),
        129.. => Err("Use at most 128 characters for your password."),
        _ => Ok(Signup {
            first,
            last,
            username,
            password,
        }),
    }
}

// Both self-service and operator-created accounts start with a private profile.
pub(in crate::identity) async fn create_account(
    tx: &mut Tx<'_>,
    email: &str,
    signup: Signup<'_>,
    hash: &str,
) -> Result<Option<String>, CheckError> {
    let Signup {
        first,
        last,
        username,
        ..
    } = signup;
    let user = random_token();
    let created=sqlx::query("INSERT INTO public.\"user\" (id,name,first_name,last_name,username,email,email_verified,created_at,updated_at)
            SELECT $1,$2,$3,$4,$5,$6,true,timezone('utc',now()),timezone('utc',now())
            WHERE NOT EXISTS(SELECT 1 FROM public.\"user\" WHERE lower(username)=$5 OR lower(email)=$6)
            ON CONFLICT DO NOTHING")
        .bind(&user).bind(format!("{first} {last}")).bind(first).bind(last).bind(username).bind(email)
        .execute(&mut **tx).await?;
    if created.rows_affected() != 1 {
        return Ok(None);
    }
    add_credential(tx, &user, hash).await?;
    ensure_profile(tx, &user).await?;
    Ok(Some(user))
}

pub(super) async fn finish_signup(
    State(auth): State<Arc<Identity>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Answer {
    if let Some(wait) = hit("finish-ip", &network(&headers), 10, 600) {
        return Ok(limited(wait));
    }
    let Some(key) = proof_key(&auth.origin, &headers) else {
        return Ok(error(
            StatusCode::FORBIDDEN,
            "NOT_CONFIRMED",
            "Confirm your email with a code first.",
        ));
    };
    let signup = match signup_input(&body) {
        Ok(input) => input,
        Err(message) => return Ok(bad("INVALID_INPUT", message)),
    };
    let expired = || {
        proof_cookie(
            &auth.origin,
            "",
            error(
                StatusCode::FORBIDDEN,
                "NOT_CONFIRMED",
                "Your confirmation has expired. Start again with your email.",
            ),
        )
    };
    let exists = || {
        proof_cookie(
            &auth.origin,
            "",
            error(
                StatusCode::CONFLICT,
                "ACCOUNT_EXISTS",
                "An account with this email already exists. Sign in instead.",
            ),
        )
    };
    let unavailable = || bad("USERNAME_TAKEN", "Username is already taken");
    let live: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public.verification WHERE identifier=$1
                AND expires_at>timezone('utc',now()))",
    )
    .bind(&key)
    .fetch_one(&auth.pool)
    .await?;
    if !live {
        return Ok(expired());
    }
    // Most username conflicts end here, before the expensive work.
    let username_taken: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM public.\"user\" WHERE lower(username)=$1)")
            .bind(signup.username)
            .fetch_one(&auth.pool)
            .await?;
    if username_taken {
        return Ok(unavailable());
    }
    // Do expensive work without occupying a DB connection, then consume the
    // proof exactly once. A username conflict rolls the deletion back.
    let mut slot = auth.hash_slot(Caller::Known).await?;
    if !auth.proof_try(&key).await? {
        return Ok(expired());
    }
    let hash = slot.hash(signup.password).await?;
    drop(slot);
    let mut tx = auth.pool.begin().await?;
    // Registration might have closed during hashing. Keep the shared row
    // lock until commit so no registration can finish after a close.
    if !sqlx::query_scalar::<_, bool>("SELECT kamille_auth.registration_open()")
        .fetch_one(&mut *tx)
        .await?
    {
        return Ok(crate::identity::routes::registration_closed());
    }
    let proof: Option<Value> = sqlx::query_scalar(
        "DELETE FROM public.verification WHERE identifier=$1
        AND expires_at>timezone('utc',clock_timestamp()) RETURNING value::jsonb",
    )
    .bind(key)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(email) = proof.and_then(|p| address(field(&p, "email"))) else {
        return Ok(expired());
    };
    if taken(&mut tx, &email).await? {
        tx.commit().await?;
        return Ok(exists());
    }
    let Some(user) = create_account(&mut tx, &email, signup, &hash).await? else {
        if taken(&mut tx, &email).await? {
            tx.commit().await?;
            return Ok(exists());
        }
        return Ok(unavailable());
    };
    auth.remember(&mut tx, &email, client_ip(&headers).as_deref())
        .await?;
    let issued = auth.issue(&mut tx, &user, &headers, false, true).await?;
    tx.commit().await?;
    Ok(proof_cookie(
        &auth.origin,
        "",
        issued.respond(json!({"ok":true})),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compatible_with_old_node_code_records() {
        assert_eq!(
            code_identifier(b"secret", SIGNUP, "a@example.com"),
            "sign-up-code:f2cad28b2f0bdae067c80ad5901494675923a92fc2dc8b41095620113d89b9de"
        );
        assert_eq!(
            signup_digest(b"secret", "a@example.com", "000012"),
            "78dcff02337160d380c7807c9dcf9ed281b43b54f1e89d91bf58121dea264c18"
        );
        let [a, b] = change_digests(
            b"secret",
            "abc",
            "a@example.com",
            "b@example.com",
            "001122",
            "001122",
        );
        assert_eq!(
            a,
            "8c6a3eff33e84534ab0612361f9f1ac7dcf0d7d15662196a0df059131a516138"
        );
        assert_ne!(a, b);
        assert_ne!(
            b,
            change_digests(
                b"secret",
                "abc",
                "a@example.com",
                "c@example.com",
                "001122",
                "001122"
            )[1]
        );
    }

    #[test]
    fn proof_cookie_is_flow_scoped_and_origin_bound() {
        let origin = "https://app.example.com";
        let out = proof_cookie(origin, "one-use", Json(json!({})).into_response());
        let cookie = out.headers()[header::SET_COOKIE].to_str().unwrap();
        for fragment in [
            "__Secure-better-auth.sign_up_proof=one-use;",
            "Path=/api/auth/sign-up/code",
            "HttpOnly",
            "SameSite=Strict",
            "; Secure",
            "Max-Age=900",
        ] {
            assert!(cookie.contains(fragment))
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            cookie.split(';').next().unwrap().parse().unwrap(),
        );
        assert_eq!(
            proof_key(origin, &headers),
            Some(format!("sign-up-proof:{}", digest("one-use")))
        );
        assert_eq!(proof_key("http://localhost", &headers), None);
    }

    #[test]
    fn validates_profile_and_preserves_password_bytes() {
        assert!(valid_code("000042"));
        assert!(!valid_code("１２３４５６"));
        let mut body =
            json!({"firstName":" Alex ","lastName":"Test","username":"a_1","password":"  secret"});
        let profile = signup_input(&body).unwrap();
        assert_eq!(profile.first, "Alex");
        assert_eq!(profile.password, "  secret");
        body["firstName"] = json!("😀".repeat(51));
        assert!(signup_input(&body).is_err());
        body["firstName"] = json!("Alex");
        body["username"] = json!("Bad");
        assert!(signup_input(&body).is_err());
    }

    #[test]
    fn link_throttles_are_independent_from_code_throttles() {
        let key = random_token();
        for _ in 0..10 {
            assert!(hit("reset", &key, 10, DAY).is_none())
        }
        assert!(hit("reset", &key, 10, DAY).is_some());
        assert!(hit("late-reset", &key, 1, HOUR).is_none());
        assert!(hit("late-reset", &key, 1, HOUR).is_some());
        assert!(throttled(&key, &key, None, &key).is_none());
        assert_eq!(throttled(&key, &key, None, &key).unwrap().status(), 429);
        refund("signup-cooldown", &key);
        assert!(throttled(&key, &key, None, &key).is_none());
        forget_reset_links(&key);
        assert!(hit("reset", &key, 10, DAY).is_none());
        assert!(hit("late-reset", &key, 1, HOUR).is_none());
    }
}
