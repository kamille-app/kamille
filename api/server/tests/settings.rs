//! Settings that a wrong value would break later, or that two places read.
use std::{fs, path::Path, process::Command};

#[test]
fn a_wrong_spotify_retention_stops_the_start() {
    let start = |days: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_kamille-api"))
            .env_clear()
            .env("KAMILLE_PUBLIC_ORIGIN", "https://home.example")
            .env("SPOTIFY_RETENTION_DAYS", days)
            .output()
            .unwrap();
        assert!(!output.status.success());
        String::from_utf8(output.stderr).unwrap()
    };
    for days in ["0", "184", "30 days", "30.5"] {
        let said = start(days);
        assert!(
            said.contains("SPOTIFY_RETENTION_DAYS must be a whole number from 1 to 183"),
            "{said}"
        );
    }
    // These go on to the next check.
    for days in ["", " 90 ", "183"] {
        assert!(start(days).contains("missing DATABASE_URL"));
    }
}

/// The API lists a service when it finds the credentials. A worker that reads
/// them in its own way can disagree, for example about a space at the end.
#[test]
fn provider_credentials_have_one_reader() {
    fn visit(directory: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                // A test sets its own values.
                && !path.ends_with("tests.rs")
                // Sign in with Apple is not a connection.
                && !path.ends_with("identity/legacy_apple.rs")
                && !path.ends_with("crates/platform/src/settings.rs")
            {
                let source = fs::read_to_string(&path).unwrap();
                let code = source.split("#[cfg(test)]").next().unwrap();
                for name in [
                    "_CLIENT_ID\"",
                    "_CLIENT_SECRET\"",
                    "\"TMDB_API_",
                    "\"HARDCOVER_CATALOG_TOKEN\"",
                    "\"SPOTIFY_RETENTION_DAYS\"",
                ] {
                    let own = |line: &str| line.contains(name) && !line.contains("settings::read(");
                    if code.lines().any(own) {
                        found.push(format!("{}: {name}", path.display()));
                    }
                }
            }
        }
    }
    let mut found = Vec::new();
    let server = Path::new(env!("CARGO_MANIFEST_DIR"));
    visit(&server.join("src"), &mut found);
    for entry in fs::read_dir(server.join("../crates")).unwrap() {
        visit(&entry.unwrap().path().join("src"), &mut found);
    }
    assert!(
        found.is_empty(),
        "read these through kamille_platform::settings: {found:#?}"
    );
}
