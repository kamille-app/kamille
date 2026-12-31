//! Native inbox proofs. Preserve in-flight sign-up and address-change codes,
//! but never let a caller decide the identity proven by a code or a link.
pub(super) mod codes;
mod devices;
mod links;
pub(super) mod mail;
pub(crate) use mail::{
    Delivery, check_in_email, notification_email, summary_email, sync_failed_email, worker_alert,
};

use super::{
    CheckError, Identity, Session, client_ip, ensure_profile, error, hash_password, random_token,
    routes::{browser, lock_current},
    verify_password,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use unicode_normalization::UnicodeNormalization;

type Tx<'a> = Transaction<'a, Postgres>;
type Answer = Result<Response, CheckError>;

pub(super) fn routes() -> Router<Arc<Identity>> {
    Router::new()
        .route("/api/auth/sign-up/code/send", post(codes::send_signup))
        .route("/api/auth/sign-up/code/verify", post(codes::verify_signup))
        .route("/api/auth/sign-up/code/finish", post(codes::finish_signup))
        .route("/api/auth/change-email/code/send", post(codes::send_change))
        .route(
            "/api/auth/change-email/code/confirm",
            post(codes::confirm_change),
        )
        .route(
            "/api/auth/request-password-reset",
            post(links::request_reset),
        )
        .route(
            "/api/auth/reset-password/{token}",
            get(links::reset_callback),
        )
        .route("/api/auth/reset-password", post(links::reset))
        .route(
            "/api/auth/send-verification-email",
            post(links::send_verification),
        )
        .route("/api/auth/verify-email", get(links::verify))
}

fn bad(code: &str, message: &str) -> Response {
    error(StatusCode::BAD_REQUEST, code, message)
}

fn unauthorized() -> Response {
    error(StatusCode::UNAUTHORIZED, "UNAUTHORIZED", "Unauthorized")
}

fn failed() -> Response {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "SEND_FAILED",
        "We couldn't send the email. Try again in a moment.",
    )
}

fn field<'a>(body: &'a Value, key: &str) -> &'a str {
    body[key].as_str().unwrap_or_default().trim()
}

pub(super) fn address(raw: &str) -> Option<String> {
    let value = raw.trim().nfc().collect::<String>().to_lowercase();
    (value.len() <= 254 && mail::domain(&value).is_some()).then_some(value)
}

fn signed(secret: &[u8], fields: &[&str]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(fields.join("\0").as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub(super) fn code_identifier(secret: &[u8], flow: &str, key: &str) -> String {
    format!(
        "{flow}-code:{}",
        signed(secret, &[&format!("{flow}-key"), key])
    )
}

fn digest(token: &str) -> String {
    hex::encode(Sha256::digest(token))
}

async fn store(
    tx: &mut Tx<'_>,
    key: &str,
    value: &str,
    seconds: i32,
) -> Result<String, CheckError> {
    let id = random_token();
    sqlx::query("INSERT INTO public.verification (id, identifier, value, expires_at, created_at, updated_at)
                 VALUES ($1,$2,$3,timezone('utc',now())+$4::integer * interval '1 second',
                         timezone('utc',now()),timezone('utc',now()))")
        .bind(&id).bind(key).bind(value).bind(seconds).execute(&mut **tx).await?;
    Ok(id)
}

async fn discard(identity: &Identity, id: &str) -> Result<(), CheckError> {
    sqlx::query("DELETE FROM public.verification WHERE id=$1")
        .bind(id)
        .execute(&identity.pool)
        .await?;
    Ok(())
}

pub(super) async fn add_credential(
    tx: &mut Tx<'_>,
    user_id: &str,
    hash: &str,
) -> Result<(), CheckError> {
    sqlx::query("INSERT INTO public.account (id, account_id, user_id, provider_id, password, created_at, updated_at)
                 VALUES ($1,$2,$2,'credential',$3,timezone('utc',now()),timezone('utc',now()))")
        .bind(random_token()).bind(user_id).bind(hash).execute(&mut **tx).await?;
    Ok(())
}

// Fixed windows like the existing in-process mail throttles. Hash keys and
// expire idle entries. The silent link budgets never influence public 429s.
struct Bucket {
    until: Instant,
    count: u32,
}
#[derive(Default)]
struct Limits {
    buckets: HashMap<[u8; 32], Bucket>,
    sweep: Option<Instant>,
}
static LIMITS: LazyLock<Mutex<Limits>> = LazyLock::new(|| Mutex::new(Limits::default()));
const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

fn bucket(scope: &str, key: &str) -> [u8; 32] {
    Sha256::digest(format!("{scope}\0{key}")).into()
}

fn hit(scope: &str, key: &str, max: u32, seconds: u64) -> Option<u64> {
    let mut limits = LIMITS.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if limits.sweep.is_none_or(|time| time <= now) {
        limits.buckets.retain(|_, b| b.until > now);
        limits.sweep = Some(now + Duration::from_secs(60));
    }
    let fresh = || Bucket {
        until: now + Duration::from_secs(seconds),
        count: 0,
    };
    let entry = limits
        .buckets
        .entry(bucket(scope, key))
        .or_insert_with(fresh);
    if entry.until <= now {
        *entry = fresh();
    }
    if entry.count >= max {
        return Some((entry.until - now).as_secs() + 1);
    }
    entry.count += 1;
    None
}

fn refund(scope: &str, key: &str) {
    if let Some(entry) = LIMITS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .buckets
        .get_mut(&bucket(scope, key))
    {
        entry.count = entry.count.saturating_sub(1);
    }
}

pub(super) fn forget_reset_links(email: &str) {
    let mut limits = LIMITS.lock().unwrap_or_else(|e| e.into_inner());
    for scope in ["reset", "late-reset"] {
        limits.buckets.remove(&bucket(scope, &email.to_lowercase()));
    }
}

fn network(headers: &HeaderMap) -> String {
    client_ip(headers).unwrap_or_else(|| "unknown".into())
}

fn limited(wait: u64) -> Response {
    (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER,wait.to_string())],
        Json(json!({"code":"RATE_LIMITED","message":format!("Too many tries. Wait {wait} seconds and try again."),"retryAfter":wait}))).into_response()
}

#[cfg(test)]
mod integration;
