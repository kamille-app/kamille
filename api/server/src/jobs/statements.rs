//! Which files of the workers, of sign-in and of the feature crates have queries that do not follow
//! `DATABASE_PREPARED_STATEMENTS` yet. A query follows it through the helpers in
//! `kamille_platform::database`. The list may only get shorter: take a file off when its
//! last query is changed, and use the helpers in a new one.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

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

/// Where a query is sent. A column such as `fetched_at` is not.
const SENT: [&str; 6] = [
    ".execute(",
    ".fetch(",
    ".fetch_all(",
    ".fetch_many(",
    ".fetch_one(",
    ".fetch_optional(",
];

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether a query is sent without saying if it may be prepared. This reads only the text.
fn forgets(source: &str) -> bool {
    let (source, _) = source.split_once("\nmod tests {").unwrap_or((source, ""));
    // With these, a file can leave out `sqlx::`.
    let imported: BTreeSet<_> = source
        .split("use sqlx::")
        .skip(1)
        .filter_map(|rest| rest.split_once(';'))
        .flat_map(|(names, _)| names.split(|c| !word(c)))
        .collect();
    let written = source.match_indices("query").filter_map(|(at, _)| {
        let (before, rest) = source.split_at(at);
        let (name, rest) = rest.split_at(rest.find(|c| !word(c))?);
        let called = ["(", "!(", "::<"].iter().any(|call| rest.starts_with(call));
        let alone = !before.ends_with(|c| word(c) || c == '.' || c == ':');
        let sqlx = before.ends_with("sqlx::") || (alone && imported.contains(name));
        (called && sqlx).then_some(rest)
    });
    let builds = imported.contains("QueryBuilder") || source.contains("sqlx::QueryBuilder");
    let built = [".build()", ".build_query_as", ".build_query_scalar"]
        .into_iter()
        .filter(|_| builds)
        .flat_map(|build| source.split(build).skip(1));
    written.chain(built).any(|query| {
        let sent = SENT.iter().filter_map(|end| query.find(end)).min();
        !query[..sent.unwrap_or(query.len())].contains(".persistent(")
    })
}

fn api() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

/// The modules that a file has only for tests, as their paths without `.rs`.
fn only_tests(file: &Path, source: &str) -> Vec<PathBuf> {
    let folder = match file.file_stem().unwrap().to_str().unwrap() {
        "mod" | "lib" | "main" => file.parent().unwrap().to_owned(),
        _ => file.with_extension(""),
    };
    let lines: Vec<_> = source.lines().map(str::trim).collect();
    let after = lines.windows(2).filter(|lines| {
        let test = ["#[cfg(test)]", "#[cfg(all(test,"];
        test.iter().any(|test| lines[0].starts_with(test))
    });
    let names = after.filter_map(|lines| lines[1].split_once("mod ")?.1.strip_suffix(';'));
    names.map(|name| folder.join(name)).collect()
}

fn look(folder: &Path, files: &mut BTreeMap<PathBuf, String>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            // Those beside `src` are tests too.
            if !path.ends_with("tests") {
                look(&path, files);
            }
        } else if path.extension().is_some_and(|end| end == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            files.insert(path, source);
        }
    }
}

#[test]
fn no_more_files_forget_the_setting_for_prepared_statements() {
    let mut files = BTreeMap::new();
    for folder in [
        "crates",
        "server/src/identity",
        "server/src/jobs",
        "server/src/public/nutrition_routes/providers/pictures",
    ] {
        look(&api().join(folder), &mut files);
    }
    let tests: Vec<_> = files
        .iter()
        .flat_map(|(file, source)| only_tests(file, source))
        .collect();
    let found: BTreeSet<_> = files
        .iter()
        .filter(|(file, source)| {
            let module = file.with_extension("");
            forgets(source) && !tests.iter().any(|test| module.starts_with(test))
        })
        .map(|(file, _)| file.strip_prefix(api()).unwrap().to_str().unwrap())
        .map(|file| file.replace('\\', "/"))
        .collect();
    let known = NOT_YET.iter().map(|file| (*file).to_owned()).collect();
    let new: Vec<_> = found.difference(&known).collect();
    assert!(
        new.is_empty(),
        "these have a query that ignores DATABASE_PREPARED_STATEMENTS: {new:#?}\n\
         Use the helpers of kamille_platform::database. The queries of a feature are converted \
         when it moves into its crate, and the list names only files that have not moved."
    );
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
        // The column is not where the first one is sent.
        (
            r#"sqlx::query("SELECT 1").bind(row.fetched_at).persistent(false).execute(db)"#,
            false,
        ),
        (
            r#"use sqlx::{PgPool, query_scalar}; query_scalar("SELECT 1").fetch_one(db)"#,
            true,
        ),
        (
            r#"use sqlx::{PgPool, query_scalar}; query_scalar("SELECT 1").persistent(false).fetch_one(db)"#,
            false,
        ),
        // Another function with such a name.
        (r#"use sqlx::PgPool; query(&uri); page.query(1)"#, false),
        (
            r#"use sqlx::QueryBuilder; QueryBuilder::new("SELECT 1").build().fetch_one(db)"#,
            true,
        ),
        (
            r#"use sqlx::QueryBuilder; QueryBuilder::new("SELECT 1").build_query_scalar::<i32>().persistent(false).fetch_one(db)"#,
            false,
        ),
        (
            "fn a() {}\nmod tests {\n sqlx::query(\"SELECT 1\").execute(db) }",
            false,
        ),
    ] {
        assert_eq!(forgets(source), forgot, "{source}");
    }
}
