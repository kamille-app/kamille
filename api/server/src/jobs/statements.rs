//! Which files of the workers, of sign-in and of the feature crates have queries that do not follow
//! `DATABASE_PREPARED_STATEMENTS` yet. A query follows it through the helpers in
//! `kamille_platform::database`. The list may only get shorter: take a file off when its
//! last query is changed, and use the helpers in a new one.
use std::{collections::BTreeSet, fs, path::Path};

const NOT_YET: &[&str] = &[
    "server/src/identity/email.rs",
    "server/src/identity/email/codes.rs",
    "server/src/identity/email/devices.rs",
    "server/src/identity/email/links.rs",
    "server/src/identity/erasure.rs",
    "server/src/identity/legacy_apple.rs",
    "server/src/identity/limits.rs",
    "server/src/identity/mod.rs",
    "server/src/identity/operator.rs",
    "server/src/identity/password.rs",
    "server/src/identity/routes.rs",
    "server/src/identity/runtime.rs",
    "server/src/identity/session.rs",
    "server/src/jobs/book_cache.rs",
    "server/src/jobs/book_catalogue.rs",
    "server/src/jobs/calendar/connection.rs",
    "server/src/jobs/calendar/mod.rs",
    "server/src/jobs/check_ins.rs",
    "server/src/jobs/covers.rs",
    "server/src/jobs/effects.rs",
    "server/src/jobs/exercise_link.rs",
    "server/src/jobs/github.rs",
    "server/src/jobs/github/connection.rs",
    "server/src/jobs/github/sync.rs",
    "server/src/jobs/hardcover.rs",
    "server/src/jobs/hardcover/account.rs",
    "server/src/jobs/hardcover/imports.rs",
    "server/src/jobs/hardcover/interactive.rs",
    "server/src/jobs/hardcover/library/mod.rs",
    "server/src/jobs/hardcover/library/pull.rs",
    "server/src/jobs/hevy.rs",
    "server/src/jobs/hevy/connection.rs",
    "server/src/jobs/hevy/import/mod.rs",
    "server/src/jobs/library_connection.rs",
    "server/src/jobs/mod.rs",
    "server/src/jobs/push.rs",
    "server/src/jobs/social.rs",
    "server/src/jobs/storage.rs",
    "server/src/jobs/strava/connection.rs",
    "server/src/jobs/strava/mod.rs",
    "server/src/jobs/strava/reports.rs",
    "server/src/jobs/summaries/mod.rs",
    "server/src/jobs/tmdb.rs",
    "server/src/jobs/tmdb/daily.rs",
    "server/src/jobs/tmdb/interactive.rs",
    "server/src/jobs/tmdb/letterboxd.rs",
    "server/src/jobs/todoist/mod.rs",
    "server/src/jobs/todoist/pull.rs",
    "server/src/jobs/whoop/connection.rs",
    "server/src/jobs/whoop/mod.rs",
    "server/src/public/nutrition_routes/providers/pictures/worker.rs",
];

/// Whether a query is sent without saying if it may be prepared. This reads only the text.
fn forgets(source: &str) -> bool {
    let (source, _) = source.split_once("\nmod tests {").unwrap_or((source, ""));
    source.split("sqlx::query").skip(1).any(|query| {
        let sent = [".fetch", ".execute("].map(|end| query.find(end));
        let end = sent.into_iter().flatten().min().unwrap_or(query.len());
        !query[..end].contains(".persistent(")
    })
}

fn api() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn look(folder: &Path, found: &mut BTreeSet<String>) {
    // These run only in tests.
    const TESTS: [&str; 5] = [
        "rehearsal.rs",
        "consumers.rs",
        "integration.rs",
        "tests.rs",
        "statements.rs",
    ];
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if path.is_dir() {
            if name != "tests" {
                look(&path, found);
            }
        } else if name.ends_with(".rs")
            && !TESTS.contains(&name)
            && forgets(&fs::read_to_string(&path).unwrap())
        {
            let path = path.strip_prefix(api()).unwrap();
            found.insert(path.to_str().unwrap().replace('\\', "/"));
        }
    }
}

#[test]
fn no_more_files_forget_the_setting_for_prepared_statements() {
    let mut found = BTreeSet::new();
    for folder in [
        "crates",
        "server/src/identity",
        "server/src/jobs",
        "server/src/public/nutrition_routes/providers/pictures",
    ] {
        look(&api().join(folder), &mut found);
    }
    let known = NOT_YET.iter().map(|file| (*file).to_owned()).collect();
    let new: Vec<_> = found.difference(&known).collect();
    assert!(new.is_empty(), "use kamille_platform::database in {new:#?}");
    let done: Vec<_> = known.difference(&found).collect();
    assert!(done.is_empty(), "take these off the list: {done:#?}");
}

#[test]
fn a_query_follows_the_setting_or_forgets_it() {
    for (source, forgot) in [
        (r#"scalar::<bool>("SELECT 1").fetch_one(db)"#, false),
        (
            r#"sqlx::query("SELECT 1").persistent(*PREPARE).execute(db)"#,
            false,
        ),
        (
            r#"sqlx::query_scalar::<_, bool>("SELECT 1").bind(1).fetch_one(db)"#,
            true,
        ),
        // The second one forgets it.
        (
            r#"sqlx::query("SELECT 1").persistent(false).execute(db); sqlx::query("SELECT 2").execute(db)"#,
            true,
        ),
        (
            "fn a() {}\nmod tests {\n sqlx::query(\"SELECT 1\").execute(db) }",
            false,
        ),
    ] {
        assert_eq!(forgets(source), forgot, "{source}");
    }
}
