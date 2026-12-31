//! Shared native identity. Only the private transport accepts gateway credentials.
mod email;
pub use email::mail::validate_mail;
pub(crate) use email::{
    Delivery, check_in_email, notification_email, summary_email, sync_failed_email, worker_alert,
};
mod erasure;
mod legacy_apple;
pub use erasure::ErasureOutcome;
mod limits;
pub mod operator;
mod password;
mod routes;
mod session;
mod token;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::NaiveDateTime;
use password::{hash_password, verify_password};
use rand::{RngCore, rngs::OsRng};
use sea_orm::{DatabaseConnection, DbBackend, FromQueryResult, SqlxPostgresConnector, Statement};
use serde_json::{Value, json};
use session::ensure_profile;
use sqlx::{PgPool, Postgres, Transaction};
use std::sync::Arc;
pub use token::CookieName;
use token::Verifier;

#[derive(PartialEq, Eq, FromQueryResult)]
pub struct Session {
    pub user_id: String,
    pub session_id: String,
    pub created_at: NaiveDateTime,
    pub expires_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CheckError {
    Unavailable,
    Busy,
    Unauthorized,
}
impl From<sqlx::Error> for CheckError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"code":code,"message":message}))).into_response()
}
impl IntoResponse for CheckError {
    fn into_response(self) -> Response {
        match self {
            Self::Unauthorized => error(
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Please sign in again.",
            ),
            _ => error(
                StatusCode::SERVICE_UNAVAILABLE,
                "AUTH_UNAVAILABLE",
                "Sign-in is temporarily unavailable.",
            ),
        }
    }
}
fn random_token() -> String {
    let mut bytes = [0; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}
fn client_ip(headers: &HeaderMap) -> Option<String> {
    let ip = headers
        .get("x-kamille-client-ip")?
        .to_str()
        .ok()?
        .parse::<std::net::IpAddr>()
        .ok()?;
    Some(match ip.to_canonical() {
        std::net::IpAddr::V6(v) => {
            std::net::Ipv6Addr::from(u128::from(v) & (u128::MAX << 64)).to_string()
        }
        v => v.to_string(),
    })
}

pub struct Identity {
    pool: PgPool,
    db: DatabaseConnection,
    verifier: Verifier,
    origin: String,
    allow_registration: bool,
    secret: Vec<u8>,
    client: reqwest::Client,
}
impl Identity {
    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub fn new(pool: PgPool, secret: &[u8], cookie: CookieName) -> Result<Self, &'static str> {
        let origin = match cookie {
            CookieName::Secure => crate::origin::DEFAULT,
            CookieName::LocalHttp => crate::origin::VITE,
        };
        Self::with_origin(pool, secret, origin)
    }

    fn with_origin(pool: PgPool, secret: &[u8], origin: &str) -> Result<Self, &'static str> {
        let cookie = if origin.starts_with("https://") {
            CookieName::Secure
        } else {
            CookieName::LocalHttp
        };
        Ok(Self {
            db: SqlxPostgresConnector::from_sqlx_postgres_pool(pool.clone()),
            pool,
            verifier: Verifier::new(secret, cookie)?,
            allow_registration: operator::registration_from_env()?,
            secret: secret.to_vec(),
            origin: origin.into(),
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .map_err(|_| "HTTP client unavailable")?,
        })
    }

    pub async fn registration_open(&self) -> Result<bool, CheckError> {
        Ok(self.allow_registration
            && sqlx::query_scalar::<_, bool>("SELECT kamille_auth.registration_open()")
                .fetch_one(&self.pool)
                .await?)
    }

    // Keep usage tracking best effort and leave the profile edit timestamp intact.
    pub async fn record_active(&self, id: &str) {
        let result = sqlx::query(
            r#"UPDATE public."user" SET last_active_at = timezone('utc', now())
               WHERE id = $1 AND (last_active_at IS NULL
                  OR last_active_at < timezone('utc', now()) - interval '15 minutes')"#,
        )
        .bind(id)
        .execute(&self.pool)
        .await;
        if result.is_err() {
            tracing::warn!("last active update failed");
        }
    }

    pub async fn available(&self, deadline: std::time::Instant) -> bool {
        let Ok(mut tx) = kamille_platform::database::until(&self.pool, deadline).await else {
            return false;
        };
        sqlx::query_scalar::<_, bool>(
            r#"SELECT has_column_privilege('public."user"', 'last_active_at', 'SELECT')
                  AND has_column_privilege('public."user"', 'last_active_at', 'UPDATE')
                  AND has_column_privilege('kamille_auth.erasures','binding','INSERT')
                  AND has_column_privilege('kamille_auth.erasures','outcome','SELECT')
                  AND has_function_privilege('kamille_auth.erasure_binding(text,text,uuid)','EXECUTE')
                  AND has_column_privilege('public."user"', 'disabled_at', 'SELECT')
                  AND NOT has_column_privilege('public."user"', 'disabled_at', 'UPDATE')
                  AND kamille_auth.registration_open() IS NOT NULL
                  AND NOT EXISTS (SELECT 1 FROM kamille_auth.lookup(NULL::text))"#,
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap_or(false)
    }

    pub async fn web_session(&self, headers: &HeaderMap) -> Result<Option<Session>, CheckError> {
        self.lookup(self.verifier.web(headers)).await
    }
    pub async fn app_session(&self, headers: &HeaderMap) -> Result<Option<Session>, CheckError> {
        self.lookup(self.verifier.app(headers)).await
    }
    async fn lookup(&self, token: Option<String>) -> Result<Option<Session>, CheckError> {
        let Some(token) = token else { return Ok(None) };
        Session::find_by_statement(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT * FROM kamille_auth.lookup($1)",
            [token.into()],
        ))
        .one(&self.db)
        .await
        .map_err(|_| CheckError::Unavailable)
    }
}

mod runtime;
pub use runtime::public_identity;
