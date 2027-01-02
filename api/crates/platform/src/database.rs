use crate::catalogue;
use kamille_shared::json::Malformed;
use sea_orm::{EntityTrait, QueryTrait, Select, sea_query::PostgresQueryBuilder};
use sea_query_binder::SqlxBinder;
use sqlx::{
    ConnectOptions, Connection, FromRow, PgConnection, PgExecutor, PgPool, Postgres, Transaction,
    postgres::{PgArguments, PgConnectOptions, PgRow},
    query::{Query, QueryAs, QueryScalar},
};
use std::{
    borrow::Cow,
    env,
    sync::LazyLock,
    time::{Duration, Instant},
};

#[cfg(any(test, feature = "queue-rehearsal"))]
pub mod line;

pub static PREPARE: LazyLock<bool> = LazyLock::new(|| {
    let value = env::var("DATABASE_PREPARED_STATEMENTS").unwrap_or_default();
    !matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "off" | "0" | "false" | "no"
    )
});

/// Why something could not be read or saved.
#[derive(Debug)]
pub enum Error {
    /// The database's own error, whole, so that whoever answers the request can
    /// tell a busy database from a real failure. Its text can hold what a person
    /// typed, so never log or send it.
    Database(sqlx::Error),
    /// The stored data, the key or a setting cannot be used. Waiting does not help.
    Unusable,
}
impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}
// Here and not beside the type, because that file names nothing that can run a query.
impl From<sqlx::Error> for catalogue::Error {
    fn from(error: sqlx::Error) -> Self {
        match state(&error).as_deref() {
            Some(BUSY) => Self::Waited,
            _ => Self::Unavailable,
        }
    }
}
impl From<Malformed> for Error {
    fn from(_: Malformed) -> Self {
        Self::Unusable
    }
}

impl Error {
    /// Whether waiting may help. See `is_busy`.
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Database(error) if is_busy(error))
    }

    /// The SQLSTATE, or `BUSY`. Nothing for data that cannot be used.
    pub fn state(&self) -> Option<Cow<'_, str>> {
        match self {
            Self::Database(error) => state(error),
            Self::Unusable => None,
        }
    }
}

// The four ways of a feature to run SQL. They follow `PREPARE`, which plain
// SQLx and SeaORM do not. Each runs on a pool, or on `&mut *tx` inside a transaction.

/// The rows of a query that SeaORM builds, so that the compiler checks its columns.
pub async fn rows<'c, E, T>(db: impl PgExecutor<'c>, select: Select<E>) -> Result<Vec<T>, Error>
where
    E: EntityTrait,
    T: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    let (sql, values) = select.into_query().build_sqlx(PostgresQueryBuilder);
    Ok(sqlx::query_as_with(&sql, values)
        .persistent(*PREPARE)
        .fetch_all(db)
        .await?)
}

/// SQL with one column, such as an SQL function with one answer.
/// ```
/// # use kamille_platform::database::scalar;
/// let _ = scalar::<Option<bool>>("SELECT public.changed($1)");
/// ```
/// Use `command` for an answer that does not matter. `()` would compile, run the
/// function and then fail, unless it returns `void`. So it does not compile:
/// ```compile_fail
/// # use kamille_platform::database::scalar;
/// let _ = scalar::<()>("SELECT public.changed($1)");
/// ```
pub fn scalar<'q, T>(sql: &'q str) -> QueryScalar<'q, Postgres, T, PgArguments>
where
    (T,): for<'r> FromRow<'r, PgRow>,
{
    const { assert!(size_of::<T>() > 0, "use command() to ignore an answer") };
    sqlx::query_scalar(sql).persistent(*PREPARE)
}

/// SQL whose answer does not matter, whatever it is. Run it with `execute`.
pub fn command(sql: &str) -> Query<'_, Postgres, PgArguments> {
    sqlx::query(sql).persistent(*PREPARE)
}

/// SQL with several columns, as a tuple or a struct with `FromRow`. A function that
/// returns a table needs `SELECT * FROM`.
pub fn record<'q, T>(sql: &'q str) -> QueryAs<'q, Postgres, T, PgArguments>
where
    T: for<'r> FromRow<'r, PgRow>,
{
    sqlx::query_as(sql).persistent(*PREPARE)
}

/// Log that a query failed, without SQL, values or connection details.
pub fn log(error: &sqlx::Error) {
    let code = error.as_database_error().and_then(|e| e.code());
    tracing::error!(
        sql_state = code.as_deref().unwrap_or("unavailable"),
        waited_for = waited_for(error),
        "database read failed"
    );
}

/// Whether a statement only waited too long: for a connection, for a lock
/// (`55P03`), or until PostgreSQL ended it (`57014`). It saved nothing, and the
/// transaction around it is undone. Every other error is a real failure.
pub fn is_busy(error: &sqlx::Error) -> bool {
    waited_for(error).is_some()
}

/// What a busy database kept the statement waiting for, in a word for the log.
pub fn waited_for(error: &sqlx::Error) -> Option<&'static str> {
    if matches!(error, sqlx::Error::PoolTimedOut) {
        return Some("connection");
    }
    match error.as_database_error()?.code()?.as_ref() {
        "55P03" => Some("lock"),
        "57014" => Some("statement"),
        _ => None,
    }
}

/// What `state` says for every error of a busy database.
pub const BUSY: &str = "busy";

/// The SQLSTATE of an error, or `BUSY`.
pub fn state(error: &sqlx::Error) -> Option<Cow<'_, str>> {
    if let Some(waited_for) = waited_for(error) {
        tracing::warn!(waited_for, "a request waited too long for the database");
        return Some(BUSY.into());
    }
    error.as_database_error()?.code()
}

/// How long a login may keep trying when the API starts, with at most half of it
/// for one try. A request waits less.
pub const START: Duration = Duration::from_secs(10);

/// Sign in for the first time and `check` what the login may do. A database that
/// is busy, restarting or locked gets until `START`, and then this is `None`. An
/// answer that waiting cannot change ends it at once.
pub async fn first_login(
    login: &str,
    options: &PgConnectOptions,
    check: impl AsyncFn(&mut PgConnection) -> sqlx::Result<bool>,
) -> Option<bool> {
    let deadline = tokio::time::Instant::now() + START;
    loop {
        let attempt = deadline.min(tokio::time::Instant::now() + START / 2);
        let mut signed_in = false;
        let result = tokio::time::timeout_at(attempt, async {
            let mut db = options.connect().await?;
            signed_in = true;
            let safe = check(&mut db).await?;
            let _ = db.close().await;
            Ok(safe)
        })
        .await;
        // The error itself can name the server or the login.
        let (reason, retry) = match result {
            Ok(Ok(true)) => return Some(true),
            Ok(Ok(false)) => {
                tracing::error!(login, "database login has unexpected rights");
                return Some(false);
            }
            Ok(Err(sqlx::Error::Io(e))) => (e.kind().to_string(), true),
            Ok(Err(sqlx::Error::Database(e))) => {
                let code = e.code().unwrap_or_default();
                // Short of resources, stopped or restarting, deadlocked, locked.
                let busy = ["53", "57", "40", "55P03"];
                let retry = busy.iter().any(|class| code.starts_with(class));
                (format!("SQLSTATE {code}"), retry)
            }
            // A proxy whose database is down hangs up before it answers about TLS.
            Ok(Err(sqlx::Error::Protocol(_))) if !signed_in => ("unexpected answer".into(), true),
            Ok(Err(sqlx::Error::Tls(_))) => ("TLS failed".into(), false),
            Ok(Err(_)) => ("unexpected answer".into(), false),
            Err(_) => ("no answer in time".into(), true),
        };
        tracing::warn!(login, signed_in, reason, "database not ready");
        if !retry {
            return signed_in.then_some(false);
        }
        let next = tokio::time::Instant::now() + Duration::from_secs(1);
        if next >= deadline {
            return None;
        }
        tokio::time::sleep_until(next).await;
    }
}

/// A transaction for one statement that PostgreSQL stops at `deadline`. Dropping a
/// query does not stop it, and its connection stays busy until the statement ends.
pub async fn until(
    pool: &PgPool,
    deadline: Instant,
) -> sqlx::Result<Transaction<'static, Postgres>> {
    let mut tx = pool.begin().await?;
    let left = deadline.saturating_duration_since(Instant::now());
    sqlx::query("SELECT set_config('statement_timeout', $1, true)")
        // Zero would mean no limit.
        .bind(left.as_millis().max(1).to_string())
        .persistent(*PREPARE)
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

// Match the provisioning manifest, including every view, without reading
// personal data. An owner URL, missing migration or missing grant fails closed.
pub async fn ready(db: impl PgExecutor<'_>) -> sqlx::Result<bool> {
    let ready = sqlx::query_scalar::<_, bool>(
        "SELECT pg_has_role(current_user, 'kamille_api_reader', 'USAGE')
          AND current_setting('transaction_read_only') = 'on'
          AND NOT EXISTS (
            SELECT FROM pg_roles WHERE rolname = 'kamille_api_writer'
              AND pg_has_role(current_user, oid, 'MEMBER')
          )
          AND NOT EXISTS (
            SELECT FROM pg_proc WHERE pronamespace = 'public'::regnamespace
              AND starts_with(proname, 'kamille_api_')
              AND has_function_privilege(oid, 'EXECUTE')
          )
          AND NOT has_any_column_privilege('public.\"user\"', 'SELECT')
          AND NOT has_any_column_privilege('public.session', 'SELECT')
          AND NOT has_any_column_privilege('public.integration_accounts', 'SELECT')
          AND NOT has_any_column_privilege('public.integration_credentials', 'SELECT')
          AND NOT EXISTS (
            SELECT FROM pg_class c WHERE c.relnamespace = 'public'::regnamespace
              AND (c.relname IN ('integration_sync_runs', 'push_devices',
                   'oauth_grants', 'oauth_clients', 'oauth_authorization_codes', 'account', 'account_feature_flags',
                   'calendar_sources','calendar_events',
                   'activity_comments', 'feed_update_comments', 'profile_pictures')
                   OR c.relname='kamille_music_cache_accounts'
                   OR starts_with(c.relname, 'spotify_'))
              AND c.relkind IN ('r','p','m','v','f')
              AND has_any_column_privilege(c.oid, 'SELECT')
          )
          AND NOT has_column_privilege('public.storage_files', 'key', 'SELECT')
          AND NOT has_column_privilege('public.storage_file_variants', 'key', 'SELECT')
          AND bool_and(
            has_column_privilege('public.' || r.key, col, 'SELECT') IS TRUE
            AND NOT has_any_column_privilege('public.' || r.key, 'INSERT,UPDATE')
            AND NOT has_table_privilege('public.' || r.key, 'DELETE,TRUNCATE')
          )
         FROM jsonb_each($1::jsonb) AS r
         CROSS JOIN LATERAL jsonb_array_elements_text(r.value) AS columns(col)
         WHERE ($2::jsonb #> ARRAY['columns', r.key] ? col) IS NOT TRUE",
    )
    .bind(include_str!("../../../reader.json"))
    // The reader may still see these, but a later migration can drop them.
    .bind(include_str!("../../../retired.json"))
    .persistent(false)
    .fetch_one(db)
    .await?;
    Ok(ready)
}

#[cfg(test)]
mod entities;
#[cfg(test)]
mod tests;
