//! Install or update the standalone schema with a dedicated deploy login. With the
//! `deploy` argument also reapply every grant, for logins that already exist.
use serde_json::Value;
use sqlx::{ConnectOptions, Connection, PgConnection, postgres::PgConnectOptions};
use std::{env, fs, process::ExitCode, str::FromStr, time::Duration};

async fn releases() -> Result<sqlx::migrate::Migrator, &'static str> {
    let path = std::path::Path::new("api/migrations");
    let migrator = sqlx::migrate::Migrator::new(path)
        .await
        .map_err(|_| "invalid SQLx migration directory")?;
    let mut expected = 1;
    for m in migrator.iter() {
        if m.version != expected
            || m.no_tx
            || m.migration_type != sqlx::migrate::MigrationType::Simple
            || m.sql.trim().is_empty()
        {
            return Err("expected consecutive transactional SQLx migrations from 0001");
        }
        expected += 1;
    }
    if expected == 1 {
        return Err("missing SQLx migrations");
    }
    Ok(migrator)
}

/// The grant SQL in the order that provisioning uses.
struct Grants {
    files: Vec<(&'static str, String)>,
    logins: [String; 2],
}

impl Grants {
    fn load() -> Result<Self, &'static str> {
        let login = |key, default: &str| match env::var(key) {
            Ok(name) if !name.is_empty() => Ok(name),
            Err(env::VarError::NotPresent) => Ok(default.to_owned()),
            _ => Err("KAMILLE_JOBS_ROLE and KAMILLE_PUSH_ROLE cannot be empty"),
        };
        let logins = [
            login("KAMILLE_JOBS_ROLE", "km_jobs")?,
            login("KAMILLE_PUSH_ROLE", "km_push")?,
        ];
        if logins[0] == logins[1] {
            return Err("KAMILLE_JOBS_ROLE and KAMILLE_PUSH_ROLE must differ");
        }
        let mut files = Vec::new();
        for name in ["reader.sql", "writer.sql", "auth.sql", "jobs.sql"] {
            let sql = fs::read_to_string(format!("api/grants/{name}"))
                .map_err(|_| "missing grant SQL in api/grants")?;
            files.push((name, sql));
        }
        files[3].1 = worker_grants(&files[3].1, &logins)?;
        Ok(Self { files, logins })
    }

    /// Check the logins before any change. The API refuses to start its workers
    /// with a login that has other memberships or administrative attributes.
    async fn check(&self, db: &mut PgConnection) -> Result<(), &'static str> {
        for name in &self.logins {
            let usable: Option<bool> = sqlx::query_scalar(
                "SELECT rolcanlogin AND NOT (rolsuper OR rolcreaterole OR rolcreatedb
                    OR rolbypassrls OR rolreplication)
                  AND NOT EXISTS (SELECT FROM pg_auth_members WHERE member = r.oid)
                 FROM pg_roles r WHERE rolname = $1",
            )
            .bind(name)
            .fetch_optional(&mut *db)
            .await
            .map_err(|_| "cannot check the database roles")?;
            match usable {
                Some(true) => {}
                Some(false) => {
                    eprintln!("Role {name} is not a plain login without memberships");
                    return Err("unsafe jobs or push role");
                }
                None => {
                    eprintln!("Role {name} does not exist. Create the login first.");
                    return Err("missing jobs or push role");
                }
            }
        }
        Ok(())
    }

    async fn apply(&self, db: &mut PgConnection) -> Result<(), &'static str> {
        for (name, sql) in &self.files {
            // Each file is one or more transactions of its own.
            if let Err(err) = sqlx::raw_sql(sql).execute(&mut *db).await {
                match err.as_database_error() {
                    Some(e) => eprintln!(
                        "Failed {name} SQLSTATE {}: {}",
                        e.code().unwrap_or_default(),
                        e.message()
                    ),
                    None => eprintln!("Failed {name}"),
                }
                return Err("The migrations are applied but the grants are incomplete");
            }
        }
        Ok(())
    }
}

/// jobs.sql is written for psql. Fill in its two role names, and stop on any
/// psql syntax other than the lines that always hold when both are given.
fn worker_grants(sql: &str, [jobs, push]: &[String; 2]) -> Result<String, &'static str> {
    const DIRECTIVES: [&str; 3] = [r"\set ON_ERROR_STOP on", r"\if :{?push_role}", r"\endif"];
    let mut out = String::new();
    for line in sql.lines().filter(|l| !DIRECTIVES.contains(l)) {
        let mut rest = line;
        while let Some((before, after)) = rest.split_once(":\"") {
            let (role, tail) = after.split_once('"').ok_or("unexpected jobs.sql")?;
            let role = match role {
                "jobs_role" => jobs,
                "push_role" => push,
                _ => return Err("unexpected variable in jobs.sql"),
            };
            out += &format!("{before}\"{}\"", role.replace('"', "\"\""));
            rest = tail;
        }
        if line.contains('\\') || line.contains(":'") || line.contains(":{") {
            return Err("unexpected psql syntax in jobs.sql");
        }
        out += rest;
        out.push('\n');
    }
    Ok(out)
}

/// How long to wait for another migrator, in whole seconds.
fn lock_wait(value: Result<String, env::VarError>) -> Result<u32, &'static str> {
    match value {
        Err(env::VarError::NotPresent) => Some(60),
        Ok(v) => v.parse().ok().filter(|n| (1..=3600).contains(n)),
        _ => None,
    }
    .ok_or("KAMILLE_MIGRATION_LOCK_SECONDS must be from 1 to 3600")
}

async fn catalog(db: &mut PgConnection, data: Value) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    let changed=sqlx::query(r#"
        INSERT INTO public.exercises (id,user_id,source,external_id,name,aliases,tracking_type,
          equipment,primary_muscles,secondary_muscles,instructions,created_at,updated_at)
        SELECT id,NULL,'catalog',"externalId",name,aliases,"trackingType",equipment,
          "primaryMuscles","secondaryMuscles",NULLIF(instructions,''),now(),now()
        FROM jsonb_to_recordset($1) AS e(id uuid,"externalId" text,name text,aliases text[],
           "trackingType" text,equipment text,"primaryMuscles" text[],"secondaryMuscles" text[],instructions text)
        -- Leave unchanged rows alone, without even locking them.
        WHERE NOT EXISTS (SELECT FROM public.exercises x
          WHERE x.user_id IS NULL AND x.source='catalog' AND x.external_id=e."externalId" AND x.deleted_at IS NULL
            AND (x.name,x.aliases,x.tracking_type,x.equipment,x.primary_muscles,x.secondary_muscles,x.instructions)
              IS NOT DISTINCT FROM (e.name,e.aliases,e."trackingType",e.equipment,
                e."primaryMuscles",e."secondaryMuscles",NULLIF(e.instructions,'')))
        ON CONFLICT(source,external_id) WHERE user_id IS NULL DO UPDATE SET
            name=excluded.name,aliases=excluded.aliases,tracking_type=excluded.tracking_type,
            equipment=excluded.equipment,primary_muscles=excluded.primary_muscles,
            secondary_muscles=excluded.secondary_muscles,instructions=excluded.instructions,
            deleted_at=NULL,updated_at=now()
    "#).bind(&data).execute(&mut *tx).await?;
    let retired = sqlx::query(
        "UPDATE public.exercises SET deleted_at=now(),updated_at=now()
      WHERE user_id IS NULL AND source='catalog' AND deleted_at IS NULL
      AND external_id NOT IN (SELECT value->>'externalId' FROM jsonb_array_elements($1))",
    )
    .bind(data)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    println!(
        "Catalog added or updated {} exercises and retired {}",
        changed.rows_affected(),
        retired.rows_affected()
    );
    Ok(())
}

async fn run() -> Result<(), &'static str> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let grants = match args.as_slice() {
        [] => None,
        [arg] if arg == "deploy" => Some(Grants::load()?),
        _ => return Err("usage: kamille-migrate [deploy]"),
    };
    let lock_wait = lock_wait(env::var("KAMILLE_MIGRATION_LOCK_SECONDS"))?;
    let migrator = releases().await?;
    let catalog_file = fs::read("web/src/lib/fitness/catalog/exercises.json")
        .map_err(|_| "missing exercise catalog")?;
    let mut data: Value =
        serde_json::from_slice(&catalog_file).map_err(|_| "invalid exercise catalog")?;
    if data["exercises"].as_array().is_none_or(Vec::is_empty) {
        return Err("empty exercise catalog");
    }
    let url = env::var("KAMILLE_MIGRATION_DATABASE_URL").map_err(|_| "missing migration URL")?;
    if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
        return Err("invalid migration URL");
    }
    let opts = PgConnectOptions::from_str(&url)
        .map_err(|_| "invalid migration URL")?
        .application_name("kamille-migrate-deploy")
        .options([("timezone", "UTC")])
        .disable_statement_logging();
    let mut db = tokio::time::timeout(Duration::from_secs(10), opts.connect())
        .await
        .map_err(|_| "database timeout")?
        .map_err(|_| "connection failed")?;
    // A single session owns the lock. Closing it releases the lock on every exit.
    // lock_timeout also bounds the wait for an advisory lock.
    sqlx::raw_sql(&format!(
        "SET lock_timeout='{lock_wait}s';
       SELECT pg_advisory_lock(831144221,1);
       SET lock_timeout='5s';
"
    ))
    .execute(&mut db)
    .await
    .map_err(|e| match e.as_database_error().and_then(|e| e.code()) {
        Some(code) if code == "55P03" => "timed out waiting for another migration to finish",
        _ => "migration setup failed",
    })?;
    if let Some(grants) = &grants {
        grants.check(&mut db).await?;
    }
    migrator.run_direct(&mut db).await.map_err(|e| {
        use sqlx::migrate::MigrateError;
        match e {
            MigrateError::ExecuteMigration(err, version) => {
                let code = err
                    .as_database_error()
                    .and_then(|e| e.code())
                    .unwrap_or_default();
                eprintln!("Failed {version} SQLSTATE {code}");
            }
            MigrateError::VersionMismatch(v) => eprintln!("Edited SQLx migration {v}"),
            MigrateError::VersionMissing(v) => eprintln!("Missing SQLx migration {v}"),
            _ => {}
        }
        "SQLx release failed"
    })?;
    catalog(&mut db, data["exercises"].take())
        .await
        .map_err(|_| "exercise catalog failed")?;
    if let Some(grants) = &grants {
        grants.apply(&mut db).await?;
        println!("The schema, exercise catalog and grants match this release");
    }
    db.close().await.map_err(|_| "database close failed")
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_grants_fill_in_quoted_roles() {
        let roles = ["jobs".to_owned(), "odd\"push".to_owned()];
        let sql = worker_grants(include_str!("../../../grants/jobs.sql"), &roles).unwrap();
        assert!(!sql.contains('\\') && !sql.contains(":\""));
        assert_eq!(sql.matches("TO \"jobs\";").count(), 2);
        assert_eq!(sql.matches("TO \"odd\"\"push\";").count(), 2);
        for unknown in [
            "\\include other.sql",
            "TO :\"other\";",
            "SELECT :'jobs_role';",
        ] {
            assert!(worker_grants(unknown, &roles).is_err(), "{unknown}");
        }
    }

    #[test]
    fn lock_wait_is_bounded() {
        assert_eq!(lock_wait(Err(env::VarError::NotPresent)), Ok(60));
        assert_eq!(lock_wait(Ok("5".into())), Ok(5));
        for bad in ["", "0", "-1", "3601", "5s"] {
            assert!(lock_wait(Ok(bad.into())).is_err(), "{bad}");
        }
    }
}
