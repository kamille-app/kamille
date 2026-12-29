use super::*;
use sqlx::{
    ConnectOptions,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{env, str::FromStr, time::Duration};

// An unset auth connection means the old gateway owns authentication.
// An incomplete configuration must not start a partially functional service.
pub async fn mount(router: Router, api_key: &str) -> Result<Router, &'static str> {
    if env::var_os("KAMILLE_AUTH_DATABASE_URL").is_none()
        && env::var_os("KAMILLE_AUTH_GATEWAY_SECRET").is_none()
    {
        return Ok(router);
    }
    let key = env::var("KAMILLE_AUTH_GATEWAY_SECRET").map_err(|_| "missing auth gateway key")?;
    let secret = env::var("BETTER_AUTH_SECRET").map_err(|_| "missing auth signing secret")?;
    let writer = env::var("KAMILLE_API_WRITE_SECRET").unwrap_or_default();
    if key.len() < 32
        || !key.bytes().all(|b| b.is_ascii_graphic())
        || key == secret
        || [api_key, writer.as_str()]
            .iter()
            .any(|k| *k == key || *k == secret)
    {
        return Err("invalid or shared auth credentials");
    }
    let auth = connect(secret.as_bytes()).await?;
    tracing::info!("private auth routes enabled");
    Ok(router.merge(auth.router(&key)))
}

pub async fn public_identity() -> Result<Arc<Identity>, &'static str> {
    let secret = env::var("BETTER_AUTH_SECRET").map_err(|_| "missing auth signing secret")?;
    for name in [
        "KAMILLE_AUTH_GATEWAY_SECRET",
        "KAMILLE_API_SECRET",
        "KAMILLE_API_WRITE_SECRET",
    ] {
        if env::var(name).is_ok_and(|v| v == secret) {
            return Err("shared auth credentials");
        }
    }
    connect(secret.as_bytes()).await.map(Arc::new)
}

async fn connect(secret: &[u8]) -> Result<Identity, &'static str> {
    let options = PgConnectOptions::from_str(
        &env::var("KAMILLE_AUTH_DATABASE_URL").map_err(|_| "missing auth database")?,
    )
    .map_err(|_| "invalid auth database URL")?
    .application_name("kamille-auth")
    .options([
        ("timezone", "UTC"),
        ("statement_timeout", "4000"),
        ("lock_timeout", "2500"),
    ])
    .disable_statement_logging();
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(3))
        .connect_with(options)
        .await
        .map_err(|_| "auth database unavailable")?;
    let ready: bool = sqlx::query_scalar(
        r#"SELECT NOT (rolsuper OR rolcreaterole OR rolcreatedb OR rolbypassrls OR rolreplication)
        AND pg_has_role('kamille_auth_service','USAGE')
        AND has_function_privilege('kamille_auth.lookup(text)','EXECUTE')
        AND (NOT $1 OR coalesce(has_function_privilege(to_regprocedure('kamille_auth.erase_account(uuid,text)'),'EXECUTE'),false))
        AND NOT has_column_privilege('public.session','token','SELECT')
        AND NOT has_column_privilege('public."user"','account_type','UPDATE')
        AND NOT has_column_privilege('public."user"','account_type','INSERT')
        AND NOT has_table_privilege('public."user"','DELETE')
        FROM pg_roles WHERE rolname=current_user"#,
    )
    .bind(env::var("KAMILLE_RUST_JOBS").as_deref()==Ok("1"))
    .fetch_one(&pool)
    .await
    .map_err(|_| "auth schema unavailable")?;
    if !ready {
        return Err("unsafe auth role");
    }
    Identity::with_origin(pool, secret, crate::origin::validate()?)
}
