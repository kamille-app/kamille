//! Settings that the API and the workers both read. Each has one reader, so
//! that a service listed as available is one that its worker can use.
use std::env;

/// A setting without the spaces around it. An empty one counts as missing.
pub fn read(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Whether this server does the work of the whole installation, with every worker in it.
pub fn standalone() -> bool {
    env::var("KAMILLE_STANDALONE").as_deref() == Ok("1")
}

/// Whether nobody looks for pictures of products.
pub fn pictures_disabled() -> bool {
    no_pictures(
        standalone(),
        env::var("KAMILLE_RUST_PICTURES").ok().as_deref(),
    )
}

/// Only a standalone server knows it. A split deployment can have a separate picture consumer.
fn no_pictures(standalone: bool, pictures: Option<&str>) -> bool {
    standalone && pictures == Some("0")
}

/// The client ID and secret of a provider's app, if both are set.
pub fn credentials(provider: &str) -> Option<(String, String)> {
    credentials_from(provider, read)
}

pub fn credentials_from(
    provider: &str,
    read: impl Fn(&str) -> Option<String>,
) -> Option<(String, String)> {
    let pair = |prefix: &str| {
        Some((
            read(&format!("{prefix}_CLIENT_ID"))?,
            read(&format!("{prefix}_CLIENT_SECRET"))?,
        ))
    };
    match provider {
        "github" => pair("GITHUB_APP"),
        "google-calendar" => pair("GOOGLE_CALENDAR").or_else(|| pair("GOOGLE")),
        "todoist" | "spotify" | "strava" | "whoop" | "hardcover" => pair(&provider.to_uppercase()),
        _ => None,
    }
}

/// The installation's own token for the Hardcover catalogue.
pub fn hardcover_catalog() -> Option<String> {
    bearer(&read("HARDCOVER_CATALOG_TOKEN")?)
}

fn bearer(value: &str) -> Option<String> {
    let (first, rest) = value.split_once(char::is_whitespace).unwrap_or((value, ""));
    let token = if first.eq_ignore_ascii_case("bearer") {
        rest.trim()
    } else {
        value
    };
    (!token.is_empty()).then(|| token.to_owned())
}

/// How requests to TMDB identify this installation.
pub enum Tmdb {
    Token(String),
    Key(String),
}

pub fn tmdb() -> Option<Tmdb> {
    tmdb_from(read)
}

fn tmdb_from(read: impl Fn(&str) -> Option<String>) -> Option<Tmdb> {
    read("TMDB_API_READ_ACCESS_TOKEN")
        .map(Tmdb::Token)
        .or_else(|| read("TMDB_API_KEY").map(Tmdb::Key))
}

/// How long to keep what Spotify sent. Checked when the API starts.
pub fn spotify_retention_days() -> Result<i32, &'static str> {
    retention(read("SPOTIFY_RETENTION_DAYS").as_deref())
}

fn retention(value: Option<&str>) -> Result<i32, &'static str> {
    value
        .map_or(Some(30), |value| value.parse().ok())
        .filter(|days| (1..=183).contains(days))
        .ok_or("SPOTIFY_RETENTION_DAYS must be a whole number from 1 to 183")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_standalone_server_says_that_nobody_looks_for_pictures() {
        for (standalone, pictures, none) in [
            (true, Some("0"), true),
            (true, Some("1"), false),
            (true, None, false),
            (false, Some("0"), false),
            (false, None, false),
        ] {
            assert_eq!(no_pictures(standalone, pictures), none);
        }
    }

    #[test]
    fn retention_has_a_default_and_a_range() {
        assert_eq!(retention(None), Ok(30));
        assert_eq!(retention(Some("1")), Ok(1));
        assert_eq!(retention(Some("183")), Ok(183));
        for value in ["0", "184", "-1", "30.5", "30 days", "0x10", "off"] {
            assert!(retention(Some(value)).is_err(), "{value}");
        }
    }

    #[test]
    fn a_catalogue_token_may_have_its_scheme_but_not_only_that() {
        assert_eq!(bearer("abc").as_deref(), Some("abc"));
        assert_eq!(bearer("Bearer  abc").as_deref(), Some("abc"));
        assert_eq!(bearer("bearer"), None);
    }

    #[test]
    fn the_tmdb_key_stands_in_for_a_missing_token() {
        let only = |name: &'static str| move |key: &str| (key == name).then(|| "value".to_owned());
        assert!(matches!(
            tmdb_from(only("TMDB_API_KEY")),
            Some(Tmdb::Key(_))
        ));
        assert!(matches!(
            tmdb_from(only("TMDB_API_READ_ACCESS_TOKEN")),
            Some(Tmdb::Token(_))
        ));
        assert!(matches!(
            tmdb_from(|_| Some("both".into())),
            Some(Tmdb::Token(_))
        ));
        assert!(tmdb_from(|_| None).is_none());
    }
}
