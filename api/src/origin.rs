//! One startup-validated browser origin for cookies, links and OAuth.
//! Never derive an issuer or a credential-bearing callback from request headers.
use std::{env, sync::LazyLock};

pub(crate) const DEFAULT: &str = "https://kamille.app";
pub(crate) const VITE: &str = "http://127.0.0.1:58081";
const LOCAL: [&str; 2] = ["http://localhost:8080", "http://127.0.0.1:8080"];
const INVALID: &str = "invalid KAMILLE_PUBLIC_ORIGIN";
const INSECURE: &str = "local HTTP requires explicit loopback configuration without ingress";

static ORIGIN: LazyLock<Result<String, &'static str>> = LazyLock::new(|| {
    let raw = match env::var("KAMILLE_PUBLIC_ORIGIN") {
        Ok(raw) => Some(raw),
        Err(env::VarError::NotPresent) => None,
        Err(_) => return Err(INVALID),
    };
    match env::var("KAMILLE_LOCAL_HTTP").as_deref() {
        Err(env::VarError::NotPresent) | Ok("0") => {
            let public_release =
                !cfg!(debug_assertions) && env::var("KAMILLE_API_MODE").as_deref() == Ok("public");
            configured_https(raw.as_deref(), public_release)
        }
        Ok("1")
            if env::var("KAMILLE_API_MODE").as_deref() == Ok("public")
                && [
                    "KAMILLE_EDGE_SECRET",
                    "KAMILLE_API_TRUSTED_PROXIES",
                    "KAMILLE_API_CLOUDFLARE_PROXIES",
                    "RAILWAY_ENVIRONMENT_ID",
                ]
                .iter()
                .all(|key| env::var_os(key).is_none()) =>
        {
            let bind = env::var("KAMILLE_API_BIND");
            let bind = match bind.as_deref() {
                Err(env::VarError::NotPresent) => "127.0.0.1",
                Ok(bind) => bind,
                Err(_) => return Err(INSECURE),
            };
            local(raw.as_deref(), bind, cfg!(debug_assertions))
        }
        _ => Err(INSECURE),
    }
});

fn configured_https(raw: Option<&str>, public_release: bool) -> Result<String, &'static str> {
    match raw {
        Some(value) => https(value),
        None if public_release => Err("missing KAMILLE_PUBLIC_ORIGIN"),
        None => Ok(DEFAULT.into()),
    }
}

pub fn privacy_contact(origin: &str) -> Option<&'static str> {
    (origin == DEFAULT).then_some("privacy@kamille.app")
}

fn https(raw: &str) -> Result<String, &'static str> {
    let value = raw.strip_suffix('/').unwrap_or(raw);
    let url = reqwest::Url::parse(value).map_err(|_| INVALID)?;
    // Equality with the serialized origin rejects credentials, paths (including
    // normalized dot segments), queries, fragments and ambiguous spellings.
    if url.scheme() != "https"
        || url.origin().ascii_serialization() != value
        || url.port() == Some(0)
        || url.domain().is_some_and(|name| {
            name.len() > 253
                || name.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                })
        })
    {
        return Err(INVALID);
    }
    Ok(value.to_owned())
}

fn local(raw: Option<&str>, bind: &str, debug: bool) -> Result<String, &'static str> {
    match raw {
        Some(value) if LOCAL.contains(&value) && matches!(bind, "0.0.0.0" | "127.0.0.1") => {
            Ok(value.into())
        }
        None if debug && bind == "127.0.0.1" => Ok(VITE.into()),
        _ => Err(INSECURE),
    }
}

pub fn validate() -> Result<&'static str, &'static str> {
    let site = ORIGIN.as_deref().map_err(|e| *e)?;
    API.as_ref().map_err(|e| *e)?;
    Ok(site)
}

// Optional HTTPS sibling for a static SPA. Browser links and the allowlisted
// integration callback URLs stay on the public site. Its static host redirects
// those callbacks (including the query) to the API.
static API: LazyLock<Result<Option<String>, &'static str>> =
    LazyLock::new(|| match env::var("KAMILLE_API_ORIGIN") {
        Ok(raw) => https(&raw).map(Some),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(_) => Err("invalid API origin"),
    });

pub fn api() -> &'static str {
    API.as_ref()
        .expect("API origin must be validated")
        .as_deref()
        .unwrap_or_else(|| public())
}

pub fn public() -> &'static str {
    validate().expect("public origin must be validated before serving")
}

// The two loopback names resolve to the same private Compose entrypoint.
// Keep browser headers exact. Even a trailing slash is not an Origin value.
pub fn accepts(canonical: &str, supplied: &str) -> bool {
    supplied == canonical || (LOCAL.contains(&canonical) && LOCAL.contains(&supplied))
}

pub fn callback(provider: &str) -> String {
    format!("{}/api/integrations/{provider}/callback", public())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_release_needs_an_explicit_https_origin() {
        assert_eq!(
            configured_https(None, true),
            Err("missing KAMILLE_PUBLIC_ORIGIN")
        );
        assert_eq!(configured_https(Some(DEFAULT), true).unwrap(), DEFAULT);
        assert_eq!(configured_https(None, false).unwrap(), DEFAULT);
        assert_eq!(privacy_contact(DEFAULT), Some("privacy@kamille.app"));
        for origin in [
            "https://kamille.app.example.org",
            "https://home.example",
            LOCAL[0],
        ] {
            assert!(privacy_contact(origin).is_none());
        }
    }

    #[test]
    fn canonical_https_only() {
        assert_eq!(https(DEFAULT).unwrap(), DEFAULT);
        assert_eq!(
            https("https://home.example:8443/").unwrap(),
            "https://home.example:8443"
        );
        for input in [
            "",
            "null",
            "http://localhost:8080",
            "http://host.example",
            "https://user:secret@host.example",
            "https://@host.example",
            "https://host.example/path",
            "https://host.example/..",
            "https://host.example//",
            "https://host.example?key=x",
            "https://host.example#",
            "https://host.example:0",
            "https://host.example\n",
            "https://*.example",
            "https://one.example,https://two.example",
        ] {
            assert_eq!(https(input), Err(INVALID));
        }
    }

    #[test]
    fn release_needs_an_explicit_local_origin_and_debug_stays_separate() {
        assert_eq!(local(None, "127.0.0.1", true).unwrap(), VITE);
        assert!(local(None, "127.0.0.1", false).is_err());
        assert!(local(None, "0.0.0.0", true).is_err());
        for canonical in LOCAL {
            assert_eq!(local(Some(canonical), "0.0.0.0", false).unwrap(), canonical);
            assert!(local(Some(canonical), "192.0.2.1", false).is_err());
            assert!(!accepts(DEFAULT, canonical));
            assert!(!accepts(VITE, canonical));
            for supplied in LOCAL {
                assert!(accepts(canonical, supplied));
            }
            for other in [
                VITE,
                DEFAULT,
                "http://localhost",
                "http://localhost:8080/",
                "http://localhost.evil:8080",
                "http://127.0.0.2:8080",
                "http://localhost:8081",
                "http://[::1]:8080",
                "null",
            ] {
                assert!(!accepts(canonical, other));
                assert!(local(Some(other), "0.0.0.0", false).is_err());
            }
        }
    }
}
