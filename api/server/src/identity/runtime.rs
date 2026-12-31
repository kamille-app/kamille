use super::*;
use sqlx::{
    ConnectOptions, PgConnection,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{env, str::FromStr, time::Duration};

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
    let ready = async |db: &mut PgConnection| {
        sqlx::query_scalar::<_, bool>(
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
    .fetch_one(db)
    .await
    };
    if !kamille_platform::database::first_login("sign-in", &options, ready)
        .await
        .ok_or("auth database unavailable")?
    {
        return Err("unsafe auth role or unavailable auth schema");
    }
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(3))
        .connect_lazy_with(options);
    Identity::with_origin(pool, secret, crate::origin::validate()?)
}
