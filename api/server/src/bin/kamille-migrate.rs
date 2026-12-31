//! Install the standalone schema on a fresh database using a dedicated deploy login.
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

async fn catalog(db: &mut PgConnection, data: Value) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    let changed=sqlx::query(r#"
        INSERT INTO public.exercises (id,user_id,source,external_id,name,aliases,tracking_type,
          equipment,primary_muscles,secondary_muscles,instructions,created_at,updated_at)
        SELECT id,NULL,'catalog',"externalId",name,aliases,"trackingType",equipment,
          "primaryMuscles","secondaryMuscles",NULLIF(instructions,''),now(),now()
        FROM jsonb_to_recordset($1) AS e(id uuid,"externalId" text,name text,aliases text[],
           "trackingType" text,equipment text,"primaryMuscles" text[],"secondaryMuscles" text[],instructions text)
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
        "Catalog updated {} exercises and retired {}",
        changed.rows_affected(),
        retired.rows_affected()
    );
    Ok(())
}

async fn run() -> Result<(), &'static str> {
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
    sqlx::raw_sql(
        "SELECT pg_advisory_lock(831144221,1);
       SET lock_timeout='5s';
",
    )
    .execute(&mut db)
    .await
    .map_err(|_| "migration setup failed")?;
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
    sqlx::query("RESET lock_timeout")
        .execute(&mut db)
        .await
        .map_err(|_| "cannot reset lock timeout")?;
    catalog(&mut db, data["exercises"].take())
        .await
        .map_err(|_| "exercise catalog failed")?;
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
