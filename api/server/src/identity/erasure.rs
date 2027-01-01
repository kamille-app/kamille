use super::*;
use axum::http::header;
use chrono::Utc;
use routes::{lock_current, locked_hash};
use std::time::{Duration, Instant};
use uuid::Uuid;

fn deletion_notice(origin: &str) -> String {
    let contact = match crate::origin::privacy_contact(origin) {
        Some(email) => format!("write to {email}"),
        None => "contact the administrator of your Kamille server".into(),
    };
    format!(
        concat!(
            "Your account, profile, activities, food log, measurements, tasks, books, ",
            "films and connected service keys were deleted. ",
            "You have been signed out everywhere. Photos and other files are erased ",
            "from storage separately, usually within an hour. If you did not ask ",
            "for this, {}."
        ),
        contact
    )
}

fn refusal(status: StatusCode, code: &str, error: &str) -> Response {
    (status, Json(json!({"code":code,"error":error}))).into_response()
}
fn expired() -> Response {
    refusal(
        StatusCode::FORBIDDEN,
        "reauth_required",
        "Sign in again to confirm it is you, then delete your account.",
    )
}
fn last_admin() -> Response {
    refusal(
        StatusCode::CONFLICT,
        "last_admin",
        "You are the only administrator. Make someone else an administrator before deleting this account.",
    )
}

pub const UNFINISHED: &str = "An earlier try to delete your account has not finished. Your connected services and AI connectors may already be disconnected. Wait ten minutes, then try again.";

fn unclear() -> ErasureOutcome {
    tracing::warn!("an account deletion had begun and could not be confirmed");
    ErasureOutcome::Unclear
}

/// Whether this is the only deletion of the account.
async fn submit(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    uid: &str,
    sid: &str,
) -> Result<bool, CheckError> {
    let binding: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT kamille_auth.erasure_binding($1,$2,$3)")
            .bind(uid)
            .bind(sid)
            .bind(id)
            .fetch_one(&mut **tx)
            .await?;
    let binding = binding.ok_or(CheckError::Unavailable)?;
    let row = sqlx::query(
        "INSERT INTO kamille_auth.erasures(id,user_id,session_id,binding)
         VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(uid)
    .bind(sid)
    .bind(binding)
    .execute(&mut **tx)
    .await?;
    Ok(row.rows_affected() == 1)
}

/// A deletion request has no transferable proof. Each transport authenticates
/// its own token again and renders only the result of the shared operation.
pub enum ErasureOutcome {
    Deleted,
    PasswordRequired,
    WrongPassword,
    RateLimited(i64),
    Expired,
    LastAdmin,
    Failed,
    /// An earlier one of this account has no end yet.
    Running,
    /// It had begun, and how it ended is not known. Most likely the account is
    /// still there, but its services may be disconnected.
    Unclear,
}

impl Identity {
    pub async fn erase_app_self(
        self: &Arc<Self>,
        headers: &HeaderMap,
        uid: &str,
        sid: &str,
        confirmation: &str,
        password: &str,
    ) -> Result<ErasureOutcome, CheckError> {
        let session = self.app_session(headers).await?;
        self.erase_current(session, uid, sid, confirmation, password)
            .await
    }

    pub async fn erase_self(
        self: &Arc<Self>,
        headers: HeaderMap,
        uid: &str,
        sid: &str,
        confirmation: &str,
        password: &str,
    ) -> Result<Response, CheckError> {
        let session = self.web_session(&headers).await?;
        let outcome = self
            .erase_current(session, uid, sid, confirmation, password)
            .await?;
        Ok(match outcome {
            ErasureOutcome::Deleted => {
                let mut response = Json(json!({"deleted":true})).into_response();
                self.set_cookie(response.headers_mut(), "", Some(0))?;
                response
            }
            ErasureOutcome::PasswordRequired => refusal(
                StatusCode::BAD_REQUEST, "password_required", "Enter your password.",
            ),
            ErasureOutcome::WrongPassword => refusal(
                StatusCode::FORBIDDEN, "wrong_password", "That password is not right.",
            ),
            ErasureOutcome::RateLimited(wait) => (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER,wait.to_string())],
                Json(json!({"code":"rate_limited","retryAfter":wait,"error":"Please try again later."})),
            ).into_response(),
            ErasureOutcome::Expired => expired(),
            ErasureOutcome::LastAdmin => last_admin(),
            ErasureOutcome::Running => refusal(StatusCode::CONFLICT, "in_progress", UNFINISHED),
            ErasureOutcome::Failed | ErasureOutcome::Unclear => refusal(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "We could not confirm that your account was deleted. Some connected services may already be disconnected. Reload this page. If you are signed out, your account was deleted. If not, try again.",
            ),
        })
    }

    /// An error means that the deletion has not begun: nothing of the account
    /// has changed. Once it has begun, there is always an outcome.
    async fn erase_current(
        self: &Arc<Self>,
        session: Option<Session>,
        uid: &str,
        sid: &str,
        confirmation: &str,
        password: &str,
    ) -> Result<ErasureOutcome, CheckError> {
        let s = session
            .filter(|s| s.user_id == uid && s.session_id == sid)
            .ok_or(CheckError::Unauthorized)?;
        let hashes: Vec<Option<String>> = sqlx::query_scalar(
            "SELECT password FROM public.account WHERE user_id=$1 AND provider_id='credential' LIMIT 2"
        ).bind(uid).fetch_all(&self.pool).await?;
        let observed = match hashes.as_slice() {
            [Some(hash)] if !hash.is_empty() => {
                if password.is_empty() {
                    return Ok(ErasureOutcome::PasswordRequired);
                }
                let wait = self.user_wait(uid).await?;
                if wait > 0 {
                    return Ok(ErasureOutcome::RateLimited(wait));
                }
                let mut slot = self.hash_slot(Caller::Known).await?;
                let wait = self.user_try(uid).await?;
                if wait > 0 {
                    return Ok(ErasureOutcome::RateLimited(wait));
                }
                if !slot.verify(password, hash).await? {
                    return Ok(ErasureOutcome::WrongPassword);
                }
                Some(hash)
            }
            [] if s.created_at.and_utc() + chrono::Duration::minutes(15) > Utc::now() => None,
            _ => return Ok(ErasureOutcome::Expired),
        };
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        let email = lock_current(&mut tx, &s).await?;
        let (username, last): (Option<String>, bool) = sqlx::query_as(
            r#"SELECT username, account_type='admin' AND NOT EXISTS (
                  SELECT 1 FROM public."user" WHERE id<>$1 AND account_type='admin'
               ) FROM public."user" WHERE id=$1"#,
        )
        .bind(uid)
        .fetch_one(&mut *tx)
        .await?;
        if username
            .as_deref()
            .filter(|u| !u.is_empty())
            .unwrap_or(&email)
            != confirmation
            || locked_hash(&mut tx, uid).await?.as_ref() != observed
        {
            return Ok(ErasureOutcome::Expired);
        }
        if last {
            return Ok(ErasureOutcome::LastAdmin);
        }
        if observed.is_some() {
            sqlx::query("DELETE FROM public.verification WHERE id=$1")
                .bind(self.try_key("user", uid))
                .execute(&mut *tx)
                .await?;
        }
        if !submit(&mut tx, id, uid, sid).await? {
            // An earlier one has no outcome: it is still running, or its process
            // stopped. Every claim first removes the records that are older than
            // ten minutes, and nothing runs that long. This one claims nothing.
            sqlx::query("SELECT kamille_auth.erase_account($1,'claim')")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            if !submit(&mut tx, id, uid, sid).await? {
                return Ok(ErasureOutcome::Running);
            }
        }
        let native = std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1");
        let mut verified = false;
        if native {
            let claim: String = sqlx::query_scalar("SELECT kamille_auth.erase_account($1,'claim')")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            match claim.as_str() {
                "last_admin" => return Ok(ErasureOutcome::LastAdmin),
                "stale" => return Ok(ErasureOutcome::Expired),
                "claimed" => {}
                _ => return Err(CheckError::Unavailable),
            }
            verified =
                sqlx::query_scalar(r#"SELECT email_verified FROM public."user" WHERE id=$1"#)
                    .bind(uid)
                    .fetch_one(&mut *tx)
                    .await?;
        }
        match tx.commit().await.map_err(CheckError::from) {
            Ok(()) => {}
            Err(CheckError::Busy) => return Err(CheckError::Busy),
            // The connection was lost, perhaps after it was saved.
            Err(_) => return Ok(unclear()),
        }
        if native {
            // Keep the claim alive if the phone loses its HTTP connection.
            let auth = self.clone();
            let uid = uid.to_owned();
            let ended =
                tokio::spawn(async move { auth.complete_claim(id, &uid, &email, verified).await });
            return Ok(match ended.await {
                Ok(Ok(outcome)) => outcome,
                _ => unclear(),
            });
        }
        // No retries of the deletion after an ambiguous provider response.
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let state = sqlx::query_scalar::<_, Option<String>>(
                "SELECT outcome FROM kamille_auth.erasures WHERE id=$1",
            )
            .bind(id)
            .fetch_one(&self.pool)
            .await;
            let Ok(state) = state else { break };
            match state.as_deref() {
                None => continue,
                Some("deleted") => return Ok(ErasureOutcome::Deleted),
                Some("failed") => return Ok(ErasureOutcome::Failed),
                Some("last_admin") => return Ok(ErasureOutcome::LastAdmin),
                Some("stale") => return Ok(ErasureOutcome::Expired),
                _ => break,
            }
        }
        Ok(unclear())
    }
    async fn complete_claim(
        &self,
        id: Uuid,
        uid: &str,
        email: &str,
        verified: bool,
    ) -> Result<ErasureOutcome, CheckError> {
        let result = self.finish_erasure(id, uid, email).await;
        if result.is_err() {
            let _ = sqlx::query("SELECT kamille_auth.erase_account($1,'fail')")
                .bind(id)
                .execute(&self.pool)
                .await;
        } else if verified && matches!(&result, Ok(ErasureOutcome::Deleted)) {
            let notice = deletion_notice(&self.origin);
            let send = email::mail::send(
                self,
                email,
                "Your Kamille account was deleted",
                &notice,
                None,
            );
            let _ = tokio::time::timeout(Duration::from_secs(5), send).await;
        }
        result
    }
    async fn finish_erasure(
        &self,
        id: Uuid,
        uid: &str,
        email: &str,
    ) -> Result<ErasureOutcome, CheckError> {
        // External revocations are best effort. Never replay them on a deadlock.
        let providers = async {
            let until = Instant::now() + Duration::from_secs(8);
            while Instant::now() < until {
                let state: String =
                    sqlx::query_scalar("SELECT kamille_auth.erase_account($1,'wait')")
                        .bind(id)
                        .fetch_one(&self.pool)
                        .await
                        .unwrap_or_default();
                match state.as_str() {
                    "ready" => return true,
                    "pending" => tokio::time::sleep(Duration::from_millis(200)).await,
                    _ => return false,
                }
            }
            // The worker was busy, or the feature of the connection is off.
            tracing::warn!("Some services could not be told about an account deletion in time");
            true
        };
        let (ready, apple) = tokio::join!(
            providers,
            tokio::time::timeout(Duration::from_secs(8), legacy_apple::revoke_all(self, uid))
        );
        if !matches!(apple, Ok(Some(()))) {
            tracing::warn!("Legacy Apple revocation could not be confirmed");
        }
        if !ready {
            return Err(CheckError::Unavailable);
        }
        for attempt in 0..3 {
            let mut tx = self.pool.begin().await?;
            sqlx::query("SET LOCAL statement_timeout='12s'")
                .execute(&mut *tx)
                .await?;
            let state =
                sqlx::query_scalar::<_, String>("SELECT kamille_auth.erase_account($1,'commit')")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await;
            if let Err(sqlx::Error::Database(e)) = &state
                && attempt < 2
                && matches!(e.code().as_deref(), Some("40001" | "40P01"))
            {
                tx.rollback().await?;
                continue;
            }
            let outcome = match state?.as_str() {
                "deleted" => {
                    self.revoke_access(&mut tx, uid, email).await?;
                    ErasureOutcome::Deleted
                }
                "last_admin" => ErasureOutcome::LastAdmin,
                "stale" => ErasureOutcome::Expired,
                _ => return Err(CheckError::Unavailable),
            };
            tx.commit().await?;
            return Ok(outcome);
        }
        Err(CheckError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_deletion_points_to_the_right_operator() {
        assert!(deletion_notice(crate::origin::DEFAULT).contains("privacy@kamille.app"));
        let notice = deletion_notice("https://home.example");
        assert!(!notice.contains("kamille.app"));
        assert!(notice.contains("administrator"));
    }

    #[tokio::test]
    async fn app_erasure_rejects_browser_cookie_and_mismatched_identity_before_any_db_access() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let auth = Arc::new(
            Identity::new(
                pool,
                b"synthetic-unavailable-test-session-key",
                CookieName::Secure,
            )
            .unwrap(),
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            format!("{}={}", auth.verifier.cookie, auth.verifier.sign("web"))
                .parse()
                .unwrap(),
        );
        assert!(matches!(
            auth.erase_app_self(&headers, "u", "s", "name", "").await,
            Err(CheckError::Unauthorized)
        ));
        for (uid, sid) in [("other", "s"), ("u", "different")] {
            let now = Utc::now().naive_utc();
            let session = Session {
                user_id: "u".into(),
                session_id: "s".into(),
                created_at: now,
                updated_at: now,
                expires_at: now + chrono::Duration::days(1),
            };
            assert!(matches!(
                auth.erase_current(Some(session), uid, sid, "name", "")
                    .await,
                Err(CheckError::Unauthorized)
            ));
        }
    }

    #[tokio::test]
    #[ignore = "requires api/parity/ci.sh disposable database"]
    async fn erasure_survives_disconnect() {
        if std::env::var("KAMILLE_RUST_JOBS").as_deref() != Ok("1") {
            return;
        }
        let password = std::env::var("AUTH_PARITY_DB_PASSWORD").unwrap();
        let port = std::env::var("PARITY_DB_PORT").unwrap();
        assert!(password.len() == 48 && password.bytes().all(|b| b.is_ascii_hexdigit()));
        let pool = PgPool::connect(&format!(
            "postgresql://kamille_parity_auth:{password}@127.0.0.1:{port}/kamille_api_test"
        ))
        .await
        .unwrap();
        let auth = Arc::new(
            Identity::new(
                pool.clone(),
                b"synthetic-erasure-proof-signing-secret",
                CookieName::LocalHttp,
            )
            .unwrap(),
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            format!(
                "{}={}",
                auth.verifier.cookie,
                auth.verifier.sign("eraseTemporaryAccount")
            )
            .parse()
            .unwrap(),
        );
        let request = tokio::spawn(async move {
            auth.erase_self(
                headers,
                "closing-account",
                "closing-session",
                "closing@example.test",
                "",
            )
            .await
        });
        let job = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                assert!(
                    !request.is_finished(),
                    "expected a pending provider disconnect"
                );
                let pending: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM kamille_auth.erasures WHERE outcome IS NULL",
                )
                .fetch_optional(&pool)
                .await
                .unwrap();
                if let Some(job) = pending {
                    break job;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        tokio::time::timeout(Duration::from_secs(13), async {
            loop {
                let outcome: Option<String> =
                    sqlx::query_scalar("SELECT outcome FROM kamille_auth.erasures WHERE id=$1")
                        .bind(job)
                        .fetch_one(&pool)
                        .await
                        .unwrap();
                if let Some(result) = outcome {
                    assert_eq!(result, "deleted");
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap();
        let gone:bool=sqlx::query_scalar(r#"SELECT NOT EXISTS (SELECT FROM public."user" WHERE id='closing-account') AND NOT EXISTS(SELECT FROM public.session WHERE user_id='closing-account')"#).fetch_one(&pool).await.unwrap();
        assert!(gone);
        pool.close().await;
    }
}
