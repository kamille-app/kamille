//! What a server runs, decided from its settings before it opens a connection. So a start that
//! is refused takes no job and answers no request.
use crate::{integration_key::Key, jobs::push};
use kamille_platform::files::{FileStore, Store};
use std::env;

/// Each of these turned on a part of the background jobs in older versions. Now a server that
/// can save runs all of them, and these do nothing.
const IGNORED: [&str; 8] = [
    "KAMILLE_STANDALONE",
    "KAMILLE_RUST_JOBS",
    "KAMILLE_RUST_BOOK_IMPORTS",
    "KAMILLE_RUST_LETTERBOXD",
    "KAMILLE_RUST_TODOIST",
    "KAMILLE_RUST_HARDCOVER",
    "KAMILLE_RUST_HEVY_EXPORT",
    "KAMILLE_RUST_GITHUB_SYNC",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    /// Nothing is saved and no job runs, whatever else is set.
    ReadOnly,
    /// Saves, and runs every job. These two are the owner's choice.
    Full { push: bool, pictures: bool },
}

/// What has to be read whole to know if it is right.
#[derive(Clone, Copy)]
struct Usable {
    encryption_key: bool,
    push_keys: bool,
    storage: bool,
}

pub fn decide() -> Result<Start, &'static str> {
    let usable = Usable {
        encryption_key: Key::load().is_some(),
        push_keys: push::configured(),
        storage: FileStore.bucket().is_some_and(|name| !name.is_empty()),
    };
    let read = |key: &str| Some(env::var_os(key)?.to_string_lossy().into_owned());
    from(read, usable)
}

fn from(read: impl Fn(&str) -> Option<String>, usable: Usable) -> Result<Start, &'static str> {
    let choice = |key| match read(key).as_deref() {
        None | Some("0") => Some(false),
        Some("1") => Some(true),
        _ => None,
    };
    if choice("KAMILLE_API_WRITER_PAUSED").ok_or("KAMILLE_API_WRITER_PAUSED must be 0 or 1")? {
        return Ok(Start::ReadOnly);
    }
    // Without this, a forgotten setting would quietly make a server that saves nothing.
    let missing = |key| read(key).is_none_or(|value| value.trim().is_empty());
    if missing("KAMILLE_API_WRITE_DATABASE_URL") {
        return Err(
            "missing KAMILLE_API_WRITE_DATABASE_URL. Set KAMILLE_API_WRITER_PAUSED=1 for a server that saves nothing",
        );
    }
    let pictures = choice("KAMILLE_RUST_PICTURES").ok_or("set KAMILLE_RUST_PICTURES to 0 or 1")?;
    let push = choice("KAMILLE_RUST_PUSH").ok_or("set KAMILLE_RUST_PUSH to 0 or 1")?;
    match (push, usable.push_keys) {
        (true, false) => return Err("invalid push credentials"),
        (false, true) => {
            return Err(
                "the keys for push are set, but push is off. Set KAMILLE_RUST_PUSH=1 or remove the APNS settings",
            );
        }
        _ => {}
    }
    if !usable.encryption_key {
        return Err("missing integration encryption key. Set INTEGRATIONS_KMS_KEY");
    }
    let mail = read("EMAIL_DELIVERY").unwrap_or_default();
    let mail = mail.trim().to_ascii_lowercase();
    if !matches!(mail.as_str(), "live" | "allowlist" | "off") {
        return Err("set explicit worker EMAIL_DELIVERY mode");
    }
    let cloudflare = ["CLOUDFLARE_ACCOUNT_ID", "CLOUDFLARE_EMAIL_API_TOKEN"];
    if mail == "live" && cloudflare.into_iter().any(missing) {
        return Err("missing worker mail configuration");
    }
    let redis = read("REDIS_URL").ok_or("missing REDIS_URL")?;
    if !redis.starts_with("redis://") && !redis.starts_with("rediss://") {
        return Err("invalid REDIS_URL");
    }
    if missing("KAMILLE_JOBS_DATABASE_URL") {
        return Err("missing KAMILLE_JOBS_DATABASE_URL");
    }
    if missing("KAMILLE_PUSH_DATABASE_URL") {
        return Err("missing KAMILLE_PUSH_DATABASE_URL");
    }
    if !usable.storage {
        return Err(
            "missing worker storage configuration. Set S3_BUCKET and the other S3 settings",
        );
    }
    Ok(Start::Full { push, pictures })
}

/// The settings that are there and do nothing.
pub fn ignored() -> Vec<&'static str> {
    let set = |key: &&str| env::var_os(key).is_some();
    IGNORED.into_iter().filter(set).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Usable = Usable {
        encryption_key: true,
        push_keys: false,
        storage: true,
    };
    const FULL: Result<Start, &str> = Ok(Start::Full {
        push: false,
        pictures: false,
    });
    /// What a server that saves needs besides its choices.
    const NEEDED: [(&str, &str); 5] = [
        (
            "KAMILLE_API_WRITE_DATABASE_URL",
            "postgresql://writer@db/kamille",
        ),
        ("KAMILLE_JOBS_DATABASE_URL", "postgresql://jobs@db/kamille"),
        ("KAMILLE_PUSH_DATABASE_URL", "postgresql://push@db/kamille"),
        ("REDIS_URL", "redis://redis:6379"),
        ("EMAIL_DELIVERY", "off"),
    ];

    /// The decision for these settings on top of what is needed. An empty value is one that is
    /// set, and `-` one that is missing.
    fn start(usable: Usable, changes: &[(&str, &str)]) -> Result<Start, &'static str> {
        let all = || changes.iter().chain(&NEEDED);
        let read = |key: &str| {
            all()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| *value)
        };
        from(
            |key| read(key).filter(|value| *value != "-").map(Into::into),
            usable,
        )
    }

    #[test]
    fn what_chose_a_part_of_the_jobs_does_nothing() {
        // Compose and a complete installation of an older version set all eight to 1.
        let complete = IGNORED.map(|name| (name, "1"));
        for (push, pictures) in [(false, false), (true, false), (false, true), (true, true)] {
            let flag = |on| if on { "1" } else { "0" };
            let mut set = complete.to_vec();
            set.push(("KAMILLE_RUST_PUSH", flag(push)));
            set.push(("KAMILLE_RUST_PICTURES", flag(pictures)));
            set.push(("KAMILLE_API_WRITER_PAUSED", "0"));
            let usable = Usable {
                push_keys: push,
                ..ALL
            };
            assert_eq!(start(usable, &set), Ok(Start::Full { push, pictures }));
            // The same when only these are left.
            assert_eq!(
                start(usable, &set[complete.len()..]),
                Ok(Start::Full { push, pictures })
            );
        }
        assert_eq!(start(ALL, &[]), FULL);
        for value in ["-", "0", "1", "2", "", "true"] {
            // All of them, one of them, and all but one.
            assert_eq!(start(ALL, &IGNORED.map(|name| (name, value))), FULL);
            for name in IGNORED {
                assert_eq!(start(ALL, &[(name, value)]), FULL);
                let mut rest = complete.to_vec();
                rest.retain(|(other, _)| *other != name);
                rest.push((name, value));
                assert_eq!(start(ALL, &rest), FULL, "{name}={value}");
                // Where the jobs were on another queue.
                rest.push(("KAMILLE_STANDALONE", "-"));
                rest.reverse();
                assert_eq!(start(ALL, &rest), FULL, "{name}={value}");
            }
        }
    }

    #[test]
    fn a_server_that_cannot_save_asks_for_nothing_else() {
        const PAUSED: (&str, &str) = ("KAMILLE_API_WRITER_PAUSED", "1");
        let nothing = Usable {
            encryption_key: false,
            push_keys: false,
            storage: false,
        };
        let none = NEEDED.map(|(name, _)| (name, "-"));
        let mut on = IGNORED.map(|name| (name, "1")).to_vec();
        on.extend([("KAMILLE_RUST_PUSH", "1"), ("KAMILLE_RUST_PICTURES", "1")]);
        let wrong = [("KAMILLE_RUST_PUSH", "on"), ("KAMILLE_RUST_PICTURES", "on")];
        let push = [("KAMILLE_RUST_PUSH", "1")];
        for usable in [ALL, nothing] {
            for rest in [&[][..], &none, &on, &push, &wrong] {
                let set: Vec<_> = [PAUSED].iter().chain(rest).copied().collect();
                assert_eq!(start(usable, &set), Ok(Start::ReadOnly));
            }
        }
        for value in ["", "2", "true", " 1"] {
            let refused = start(ALL, &[(PAUSED.0, value)]).unwrap_err();
            assert_eq!(refused, "KAMILLE_API_WRITER_PAUSED must be 0 or 1");
        }
        for value in ["-", "", " "] {
            let refused = start(ALL, &[("KAMILLE_API_WRITE_DATABASE_URL", value)]).unwrap_err();
            assert!(refused.contains("KAMILLE_API_WRITE_DATABASE_URL"));
            assert!(refused.contains("KAMILLE_API_WRITER_PAUSED=1"));
        }
    }

    #[test]
    fn push_and_pictures_are_off_unless_they_are_on() {
        let keys = Usable {
            push_keys: true,
            ..ALL
        };
        for value in ["-", "0"] {
            let push = [("KAMILLE_RUST_PUSH", value)];
            assert_eq!(start(ALL, &push), FULL);
            // Somebody who set the keys wants push.
            let refused = start(keys, &push).unwrap_err();
            assert!(refused.contains("KAMILLE_RUST_PUSH=1") && refused.contains("APNS"));
            assert_eq!(start(ALL, &[("KAMILLE_RUST_PICTURES", value)]), FULL);
        }
        let push = start(ALL, &[("KAMILLE_RUST_PUSH", "1")]);
        assert_eq!(push, Err("invalid push credentials"));
        for value in ["", "true", "off", " 0", "2"] {
            for name in ["KAMILLE_RUST_PUSH", "KAMILLE_RUST_PICTURES"] {
                let refused = start(keys, &[(name, value)]).unwrap_err();
                assert!(refused.contains(name) && refused.contains("to 0 or 1"));
            }
        }
    }

    #[test]
    fn what_is_missing_is_named() {
        for name in [
            "KAMILLE_JOBS_DATABASE_URL",
            "KAMILLE_PUSH_DATABASE_URL",
            "REDIS_URL",
            "EMAIL_DELIVERY",
        ] {
            assert!(start(ALL, &[(name, "-")]).unwrap_err().contains(name));
        }
        assert!(
            start(ALL, &[("REDIS_URL", "http://redis")])
                .unwrap_err()
                .contains("REDIS_URL")
        );
        for (usable, name) in [
            (
                Usable {
                    encryption_key: false,
                    ..ALL
                },
                "INTEGRATIONS_KMS_KEY",
            ),
            (
                Usable {
                    storage: false,
                    ..ALL
                },
                "S3_BUCKET",
            ),
        ] {
            assert!(start(usable, &[]).unwrap_err().contains(name));
        }
        let live = [
            ("EMAIL_DELIVERY", " Live "),
            ("CLOUDFLARE_ACCOUNT_ID", "account"),
            ("CLOUDFLARE_EMAIL_API_TOKEN", "token"),
        ];
        assert_eq!(start(ALL, &live), FULL);
        assert!(start(ALL, &live[..2]).is_err());
    }
}
