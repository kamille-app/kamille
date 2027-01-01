//! The addresses of the services outside. Stored tokens and client secrets go to
//! them, so a normal build has no way to change one.
#[cfg(all(feature = "queue-rehearsal", not(debug_assertions)))]
compile_error!(
    "The feature queue-rehearsal is only for tests: this build would send nothing to the connected services. Build without the feature, or without --release."
);

#[cfg(feature = "queue-rehearsal")]
pub use rehearsal::{service, stand_in, stand_in_at};

/// The address of an outside service. Only a rehearsal build has another one.
#[cfg(not(feature = "queue-rehearsal"))]
pub const fn service(address: &'static str) -> &'static str {
    address
}

// A constant: nothing at run time can have a say in it.
#[cfg(not(feature = "queue-rehearsal"))]
const _: () = assert!(matches!(service("a").as_bytes(), b"a"));

/// A rehearsal never asks a real service. Without a stand-in, its requests go to
/// a port of this machine where nothing answers.
#[cfg(feature = "queue-rehearsal")]
mod rehearsal {
    use std::{net::SocketAddr, sync::OnceLock};

    static STAND_IN: OnceLock<SocketAddr> = OnceLock::new();

    /// For a test in this process. Only once, and before the first request.
    pub fn stand_in_at(address: SocketAddr) {
        let address = accept(&address.to_string());
        STAND_IN.set(address).expect("a stand-in is already in use");
    }

    /// The address from that test, or from the one that started this process.
    pub fn stand_in() -> SocketAddr {
        *STAND_IN.get_or_init(|| match std::env::var("KAMILLE_REHEARSAL_STAND_IN") {
            Ok(address) => accept(&address),
            Err(std::env::VarError::NotPresent) => ([127, 0, 0, 1], 1).into(),
            Err(e) => panic!("{e}"),
        })
    }

    fn accept(address: &str) -> SocketAddr {
        let address = super::loopback(address).unwrap();
        let around = super::goes_around_proxy(address, |name| std::env::var(name).ok());
        assert!(around, "add {} to NO_PROXY", address.ip());
        address
    }

    /// The stand-in keeps the name of the service as the first part of the path.
    pub fn service(address: &'static str) -> &'static str {
        let rest = address.strip_prefix("https://").unwrap();
        String::leak(format!("http://{}/{rest}", stand_in()))
    }
}

#[cfg(any(test, feature = "queue-rehearsal"))]
pub(crate) fn loopback(address: &str) -> Result<std::net::SocketAddr, String> {
    address
        .parse()
        .ok()
        .filter(|address: &std::net::SocketAddr| address.ip().is_loopback())
        .ok_or_else(|| format!("{address} is not an address of this machine"))
}

/// Whether requests for the stand-in reach it and not the proxy of this process.
/// Without a stand-in they may: a test lets its proxy count what leaves.
#[cfg(any(test, feature = "queue-rehearsal"))]
fn goes_around_proxy(address: std::net::SocketAddr, env: impl Fn(&str) -> Option<String>) -> bool {
    let set = |name: &str| env(name).or_else(|| env(&name.to_lowercase()));
    let listed = |hosts: String| {
        let ip = address.ip().to_string();
        hosts
            .split(',')
            .any(|host| [ip.as_str(), "*"].contains(&host.trim()))
    };
    (set("HTTP_PROXY").is_none() && set("ALL_PROXY").is_none())
        || set("NO_PROXY").is_some_and(listed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_is_on_this_machine() {
        for address in ["127.0.0.1:58085", "127.1.2.3:1", "[::1]:58085"] {
            assert_eq!(loopback(address).unwrap().to_string(), address);
        }
        for address in [
            "203.0.113.7:443",
            "0.0.0.0:80",
            "10.0.0.1:80",
            "[2001:db8::1]:443",
            "[::ffff:203.0.113.7]:443",
            "127.0.0.1",
            "127.0.0.1:80@203.0.113.7",
            "127.0.0.1.example.com:80",
            "localhost:80",
            "http://127.0.0.1:80",
            "",
        ] {
            assert!(loopback(address).is_err(), "{address}");
        }
    }

    #[test]
    fn a_proxy_does_not_see_what_the_stand_in_gets() {
        let address = loopback("127.0.0.1:58085").unwrap();
        let around = |set: &[(&str, &str)]| {
            goes_around_proxy(address, |name| {
                let found = set.iter().find(|(known, _)| *known == name);
                found.map(|(_, value)| value.to_string())
            })
        };
        assert!(around(&[]));
        // Only for requests with https, and the stand-in has none of those.
        assert!(around(&[("HTTPS_PROXY", "http://proxy")]));
        for proxy in ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
            let proxy = (proxy, "http://proxy");
            assert!(!around(&[proxy]));
            assert!(!around(&[proxy, ("NO_PROXY", "localhost,10.127.0.0.1")]));
            assert!(around(&[proxy, ("NO_PROXY", "localhost, 127.0.0.1")]));
            assert!(around(&[proxy, ("no_proxy", "*")]));
        }
    }

    #[test]
    fn only_a_rehearsal_build_changes_an_address() {
        let address = "https://api.example.com/v1";
        #[cfg(not(feature = "queue-rehearsal"))]
        assert_eq!(service(address), address);
        #[cfg(feature = "queue-rehearsal")]
        assert_eq!(service(address), "http://127.0.0.1:1/api.example.com/v1");
    }
}
