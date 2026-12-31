use sqlx::{PgExecutor, PgPool, Postgres, Transaction};
use std::{env, sync::LazyLock, time::Instant};

pub static PREPARE: LazyLock<bool> = LazyLock::new(|| {
    let value = env::var("DATABASE_PREPARED_STATEMENTS").unwrap_or_default();
    !matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "off" | "0" | "false" | "no"
    )
});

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
pub async fn ready(db: impl PgExecutor<'_>) -> bool {
    let check = sqlx::query_scalar::<_, bool>(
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
    .await;
    matches!(check, Ok(true))
}
