use kamille_shared::json::Malformed;
use sea_orm::{EntityTrait, QueryTrait, Select, sea_query::PostgresQueryBuilder};
use sea_query_binder::SqlxBinder;
use sqlx::{
    ConnectOptions, Connection, FromRow, PgConnection, PgExecutor, PgPool, Postgres, Transaction,
    postgres::{PgArguments, PgConnectOptions, PgRow},
    query::QueryScalar,
};
use std::{
    borrow::Cow,
    env,
    sync::LazyLock,
    time::{Duration, Instant},
};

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
impl From<Malformed> for Error {
    fn from(_: Malformed) -> Self {
        Self::Unusable
    }
}

/// The rows of a query that names its columns. SeaORM builds it, so the compiler
/// checks them. SQLx runs it, because SeaORM cannot follow `PREPARE`.
pub async fn rows<E, T>(pool: &PgPool, select: Select<E>) -> Result<Vec<T>, Error>
where
    E: EntityTrait,
    T: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    let (sql, values) = select.into_query().build_sqlx(PostgresQueryBuilder);
    Ok(sqlx::query_as_with(&sql, values)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await?)
}

/// A query for one value, such as the answer of an SQL function. It follows
/// `PREPARE`, which a plain `sqlx::query_scalar` does not.
pub fn scalar<'q, T>(sql: &'q str) -> QueryScalar<'q, Postgres, T, PgArguments>
where
    (T,): for<'r> FromRow<'r, PgRow>,
{
    sqlx::query_scalar(sql).persistent(*PREPARE)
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
         CROSS JOIN LATERAL jsonb_array_elements_text(r.value) AS columns(col)",
    )
    .bind(include_str!("../../../reader.json"))
    .persistent(false)
    .fetch_one(db)
    .await?;
    Ok(ready)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use std::{fs, path::Path};

    /// The view and the columns of a file in `src/outbound/entities`. It knows no
    /// other attributes than these, because one could give a column another name.
    fn columns(entity: &str) -> Result<(String, Vec<String>), String> {
        let (_, model) = entity.split_once("DeriveEntityModel").ok_or("no entity")?;
        let (model, _) = model.split_once("\n}").ok_or("no end")?;
        let (mut view, mut columns) = (None, vec![]);
        for line in model.lines().map(str::trim) {
            let table = "#[sea_orm(schema_name = \"public\", table_name = \"";
            if let Some(name) = line.strip_prefix(table) {
                view = name.strip_suffix("\")]").map(str::to_owned);
            } else if let Some(field) = line.strip_prefix("pub ") {
                if let Some((name, _)) = field.split_once(':') {
                    columns.push(name.trim_start_matches("r#").to_owned());
                }
            } else if line.starts_with('#')
                && line != "#[sea_orm(primary_key, auto_increment = false)]"
            {
                return Err(format!("{line} is new to this test"));
            }
        }
        Ok((view.ok_or("no view in the schema public")?, columns))
    }

    /// One column too many, and a whole query fails for lack of rights.
    #[test]
    fn the_reader_may_see_every_column_of_every_entity() {
        let rights: Value = serde_json::from_str(include_str!("../../../reader.json")).unwrap();
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut views = vec![];
        for feature in fs::read_dir(crates).unwrap() {
            let folder = feature.unwrap().path().join("src/outbound/entities");
            for file in fs::read_dir(folder).into_iter().flatten() {
                let file = file.unwrap().path();
                let found = columns(&fs::read_to_string(&file).unwrap());
                let (view, columns) = found.unwrap_or_else(|e| panic!("{}: {e}", file.display()));
                assert!(!columns.is_empty(), "{view}");
                let allowed = rights[&view].as_array();
                let allowed = allowed.unwrap_or_else(|| panic!("the reader may not see {view}"));
                for column in columns {
                    assert!(allowed.contains(&json!(column)), "{view}.{column}");
                }
                views.push(view);
            }
        }
        assert!(views.iter().any(|view| view == "kamille_api_music_plays"));
    }

    #[test]
    fn an_entity_it_cannot_read_is_an_error() {
        let entity = |attribute: &str| {
            format!(
                "#[derive(DeriveEntityModel)]\n#[sea_orm(schema_name = \"public\", table_name = \"v\")]\npub struct Model {{\n    {attribute}\n    pub r#type: String,\n    pub b: i32,\n}}\n"
            )
        };
        let plain = columns(&entity("/// Text with a colon: here."));
        assert_eq!(plain, Ok(("v".into(), vec!["type".into(), "b".into()])));
        for bad in [
            entity("#[sea_orm(column_name = \"c\")]"),
            entity("").replace("public", "private"),
            entity("").replace("DeriveEntityModel", "Clone"),
        ] {
            assert!(columns(&bad).is_err(), "{bad}");
        }
    }
}
