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
    workers: [Worker; 2],
}

struct Worker {
    login: String,
    /// Functions that jobs.sql grants only to the other worker login.
    foreign: Vec<String>,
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
        let [jobs, push] = exclusive(&files[3].1)?;
        files[3].1 = worker_grants(&files[3].1, &logins)?;
        let [jobs_login, push_login] = logins;
        let workers = [
            Worker {
                login: jobs_login,
                foreign: push,
            },
            Worker {
                login: push_login,
                foreign: jobs,
            },
        ];
        Ok(Self { files, workers })
    }

    /// Check the logins before any change. The API refuses to start its workers
    /// with any of these. No grant below takes a right away again.
    async fn check(&self, db: &mut PgConnection) -> Result<(), &'static str> {
        for Worker { login, foreign } in &self.workers {
            let problem: Option<Option<String>> = sqlx::query_scalar(concat!(
                "SELECT CASE
                   WHEN NOT rolcanlogin OR rolsuper OR rolcreaterole OR rolcreatedb
                     OR rolbypassrls OR rolreplication
                     OR EXISTS (SELECT FROM pg_auth_members WHERE member = r.oid)
                   THEN 'is not a plain login without memberships'
                   WHEN has_schema_privilege(r.oid, 'public', 'CREATE')
                   THEN 'can create objects in the public schema'
                   -- An older schema may not have every function yet.
                   WHEN EXISTS (SELECT FROM unnest($2::text[]) AS f(signature)
                     WHERE has_function_privilege(r.oid, to_regprocedure(signature), 'EXECUTE'))
                   THEN 'can already run functions of the other worker login. Are the two names swapped?'
                   WHEN EXISTS (SELECT FROM pg_catalog.pg_class c
                     WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r','p','v','m')
                     AND (", include_str!("../restricted_tables.sql"), "))
                   THEN 'has direct access to tables'
                 END FROM pg_roles r WHERE rolname = $1"
            ))
            .bind(login)
            .bind(foreign)
            .fetch_optional(&mut *db)
            .await
            .map_err(|_| "cannot check the database roles")?;
            match problem {
                Some(None) => {}
                Some(Some(problem)) => {
                    eprintln!("Role {login} {problem}");
                    return Err("unsafe jobs or push role");
                }
                None => {
                    eprintln!("Role {login} does not exist. Create the login first.");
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

/// The functions that jobs.sql grants to the jobs login, then to the push login.
/// Refuse any line of an unknown form, so that no grant is left out unnoticed.
fn granted(sql: &str) -> Result<[Vec<String>; 2], &'static str> {
    const START: &str = "GRANT EXECUTE ON FUNCTION";
    const ENDS: [&str; 2] = [r#"TO :"jobs_role";"#, r#"TO :"push_role";"#];
    let signature = |line: &str| {
        let line = line.strip_suffix(',').unwrap_or(line);
        let (name, arguments) = line.strip_prefix("public.")?.split_once('(')?;
        let arguments = arguments.strip_suffix(')')?;
        let word = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        (!name.is_empty()
            && name.chars().all(word)
            && arguments.chars().all(|c| word(c) || ",[]".contains(c)))
        .then(|| line.to_owned())
    };
    let mut roles = [Vec::new(), Vec::new()];
    let mut block: Option<Vec<String>> = None;
    for line in sql.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("--") {
            continue;
        }
        if let Some(functions) = &mut block {
            if let Some(role) = ENDS.iter().position(|end| *end == line) {
                roles[role].append(functions);
                block = None;
            } else {
                functions
                    .push(signature(line).ok_or("expected one function per line in jobs.sql")?);
            }
        } else if line == START {
            block = Some(Vec::new());
        } else {
            let usage = line.strip_prefix("GRANT USAGE ON SCHEMA public ");
            if !matches!(line, "BEGIN;" | "COMMIT;")
                && !line.starts_with('\\')
                && !usage.is_some_and(|end| ENDS.contains(&end))
            {
                return Err("unexpected statement in jobs.sql");
            }
        }
    }
    if block.is_some() || roles.iter().any(Vec::is_empty) {
        return Err("unexpected function lists in jobs.sql");
    }
    Ok(roles)
}

/// The functions that jobs.sql grants only to the jobs login, and only to push.
fn exclusive(sql: &str) -> Result<[Vec<String>; 2], &'static str> {
    let [jobs, push] = granted(sql)?;
    let only = |own: &[String], other: &[String]| -> Vec<String> {
        let own = own.iter().filter(|f| !other.contains(f));
        own.cloned().collect()
    };
    let lists = [only(&jobs, &push), only(&push, &jobs)];
    if lists.iter().any(Vec::is_empty) {
        return Err("unexpected function lists in jobs.sql");
    }
    Ok(lists)
}

/// jobs.sql is written for psql. Fill in its two role names and drop the lines
/// that always hold when both are given. Refuse every other backslash and every
/// other colon outside a cast, which covers all other psql syntax.
fn worker_grants(sql: &str, [jobs, push]: &[String; 2]) -> Result<String, &'static str> {
    const DIRECTIVES: [&str; 3] = [r"\set ON_ERROR_STOP on", r"\if :{?push_role}", r"\endif"];
    let plain = |text: &str| {
        if text.replace("::", "").contains(['\\', ':']) {
            return Err("unexpected psql syntax in jobs.sql");
        }
        Ok(())
    };
    let mut out = String::new();
    for line in sql.lines().filter(|l| !DIRECTIVES.contains(l)) {
        let mut rest = line;
        while let Some((before, after)) = rest.split_once(":\"") {
            plain(before)?;
            let (role, tail) = after.split_once('"').ok_or("unexpected jobs.sql")?;
            let role = match role {
                "jobs_role" => jobs,
                "push_role" => push,
                _ => return Err("unexpected variable in jobs.sql"),
            };
            out += &format!("{before}\"{}\"", role.replace('"', "\"\""));
            rest = tail;
        }
        plain(rest)?;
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
        println!("Applied the migrations, exercise catalog and grants of this release");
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
            "GRANT USAGE ON SCHEMA public TO :jobs_role;",
            "\\if :{?other}",
            "SELECT 1::\"char\";",
        ] {
            assert!(worker_grants(unknown, &roles).is_err(), "{unknown}");
        }
        assert_eq!(
            worker_grants("SELECT '1'::int;", &roles).unwrap(),
            "SELECT '1'::int;\n"
        );
    }

    // The workers check most of these at startup. Keep both lists in step.
    #[test]
    fn exclusive_functions_match_the_startup_check() {
        let [jobs, push] = exclusive(include_str!("../../../grants/jobs.sql")).unwrap();
        assert_eq!(push.len(), 4);
        // Granted to the jobs login but left out of the startup check.
        let unchecked = [
            "public.kamille_worker_link_claim()",
            "public.kamille_worker_link_rows(uuid,uuid,boolean)",
            "public.kamille_worker_link_apply(uuid,uuid,jsonb)",
            "public.kamille_worker_watch_claim()",
            "public.kamille_worker_watch_ack(uuid,uuid)",
            "public.kamille_worker_follow_seasons(uuid,timestamp)",
        ];
        let startup = include_str!("../jobs/mod.rs");
        for (list, comparison, unchecked) in [(jobs, "<> $1", &unchecked[..]), (push, "= $1", &[])]
        {
            let checked: Vec<_> = startup
                .lines()
                .filter(|line| line.ends_with(comparison))
                .filter_map(|line| line.split_once("has_function_privilege('"))
                .map(|(_, rest)| rest.split('\'').next().unwrap())
                .collect();
            for signature in &checked {
                assert!(list.iter().any(|f| f == signature), "{signature}");
            }
            let missing: Vec<_> = list
                .iter()
                .filter(|f| !checked.contains(&f.as_str()))
                .collect();
            assert_eq!(missing, unchecked);
        }
    }

    // A change of format may not drop a function from the role check.
    #[test]
    fn every_grant_is_read_or_refused() {
        let sql = include_str!("../../../grants/jobs.sql");
        let lists = granted(sql).unwrap();
        for function in lists[0].iter().take(lists[0].len() - 1) {
            let line = format!("  {function},\n");
            assert_eq!(
                sql.matches(&line).count(),
                1 + lists[1].iter().filter(|f| *f == function).count()
            );
            // Two functions on one line are refused.
            assert!(granted(&sql.replacen(&line, &format!("  {function}, "), 1)).is_err());
            // A function in a second grant for the same login still counts.
            let second =
                format!("COMMIT;\nGRANT EXECUTE ON FUNCTION\n  {function}\nTO :\"jobs_role\";\n");
            let moved = sql.replacen(&line, "", 1).replacen("COMMIT;\n", &second, 1);
            let [mut jobs, push] = granted(&moved).unwrap();
            jobs.sort();
            let mut expected = lists[0].clone();
            expected.sort();
            assert_eq!([jobs, push], [expected, lists[1].clone()]);
        }
        for (from, to) in [
            (
                "TO :\"jobs_role\";\nCOMMIT",
                "TO :\"jobs_role\", :\"push_role\";\nCOMMIT",
            ),
            ("GRANT EXECUTE ON FUNCTION\n", "GRANT EXECUTE ON FUNCTION "),
            ("GRANT EXECUTE", "grant execute"),
            (
                "public.kamille_worker_badges()",
                "public.kamille_worker_badges() -- note",
            ),
            ("public.kamille_worker_badges()", "kamille_worker_badges()"),
            (
                "COMMIT;",
                "GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA public TO :\"jobs_role\";",
            ),
        ] {
            assert!(sql.contains(from), "{from}");
            assert!(granted(&sql.replacen(from, to, 1)).is_err(), "{to}");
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
