//! Resolve once per hop, refuse mixed public/private DNS answers, and pin the
//! transport to that exact answer. The URL host remains the TLS identity. For pages and
//! pictures at an address that a person or another service gave.
use ipnet::IpNet;
use reqwest::{Client, header};
use std::{
    net::{IpAddr, SocketAddr},
    sync::LazyLock,
    time::Duration,
};
use tokio::{net::lookup_host, time::timeout};
use url::Url;

#[derive(Debug, Clone, Copy)]
pub enum Error {
    Blocked,
    Unreachable,
    Refused,
    NotFound,
    Timeout,
    TooLarge,
    Unreadable,
}

pub fn public(ip: IpAddr) -> bool {
    static SPECIAL: LazyLock<Vec<IpNet>> = LazyLock::new(|| {
        "0.0.0.0/8 10.0.0.0/8 100.64.0.0/10 127.0.0.0/8 169.254.0.0/16 172.16.0.0/12 192.0.0.0/24 192.0.2.0/24 192.88.99.0/24 192.168.0.0/16 198.18.0.0/15 198.51.100.0/24 203.0.113.0/24 224.0.0.0/4 240.0.0.0/4 2001::/23 2001:db8::/32 2002::/16 3fff::/20".split_ascii_whitespace().map(|s|s.parse().unwrap()).collect()
    });
    if let IpAddr::V6(addr) = ip
        && addr.segments()[0] & 0xe000 != 0x2000
    {
        return false;
    }
    !SPECIAL.iter().any(|n| n.contains(&ip))
}
pub fn host(url: &Url) -> Result<&str, Error> {
    let name = url.domain().ok_or(Error::Blocked)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > 4096
        || name.len() > 253
        || !name.contains('.')
        || name.split('.').any(|s| {
            s.is_empty()
                || s.len() > 63
                || s.starts_with('-')
                || s.ends_with('-')
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || [
            ".localhost",
            ".local",
            ".internal",
            ".corp",
            ".localdomain",
            ".home.arpa",
            ".onion",
            ".test",
            ".invalid",
        ]
        .iter()
        .any(|suffix| name.ends_with(suffix))
    {
        return Err(Error::Blocked);
    }
    Ok(name)
}
fn checked(addrs: Vec<SocketAddr>) -> Result<Vec<SocketAddr>, Error> {
    if addrs.is_empty() {
        return Err(Error::Unreachable);
    }
    if addrs.iter().any(|addr| !public(addr.ip())) {
        return Err(Error::Blocked);
    }
    Ok(addrs)
}
async fn download(mut url: Url, image: bool) -> Result<(Url, Vec<u8>), Error> {
    let catalogue = image && url.domain() == Some("assets.hardcover.app");
    if catalogue && url.path() == "/" {
        return Err(Error::Blocked);
    }
    let cap = if image { 8_000_000 } else { 3_000_000 };
    for _ in 0..=5 {
        let name = host(&url)?;
        let port = url.port_or_known_default().ok_or(Error::Blocked)?;
        let fqdn = format!("{name}.");
        let addresses = checked(
            lookup_host((fqdn.as_str(), port))
                .await
                .map_err(|_| Error::Unreachable)?
                .collect(),
        )?;
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .resolve_to_addrs(name, &addresses)
            .user_agent("Mozilla/5.0 (compatible; Kamille/1.0; recipe import)")
            .build()
            .map_err(|_| Error::Unreachable)?;
        let mut reply = client
            .get(url.clone())
            .header(
                header::ACCEPT,
                if image {
                    "image/jpeg,image/png,image/webp"
                } else {
                    "text/html,application/xhtml+xml"
                },
            )
            .header(header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(|_| Error::Unreachable)?;
        if !reply
            .remote_addr()
            .is_some_and(|peer| addresses.contains(&peer))
        {
            return Err(Error::Blocked);
        }
        match reply.status().as_u16() {
            301 | 302 | 303 | 307 | 308 => {
                if catalogue {
                    return Err(Error::Blocked);
                }
                let location = reply
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|s| s.to_str().ok())
                    .ok_or(Error::Unreachable)?;
                let next = url.join(location).map_err(|_| Error::Unreachable)?;
                if url.scheme() == "https" && next.scheme() != "https" {
                    return Err(Error::Blocked);
                }
                url = next;
                continue;
            }
            404 | 410 => return Err(Error::NotFound),
            401 | 403 | 429 => return Err(Error::Refused),
            200..=299 => {}
            _ => return Err(Error::Unreachable),
        }
        if reply.content_length().is_some_and(|size| size > cap as u64) {
            return Err(Error::TooLarge);
        }
        if reply
            .headers()
            .get(header::CONTENT_ENCODING)
            .is_some_and(|h| h != "identity")
        {
            return Err(Error::Unreadable);
        }
        let mime = reply
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|s| s.to_str().ok())
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if image && !matches!(mime.as_str(), "image/jpeg" | "image/webp" | "image/png")
            || !image && !matches!(mime.as_str(), "" | "text/html" | "application/xhtml+xml")
        {
            return Err(Error::Unreadable);
        }
        let mut bytes = vec![];
        while let Some(chunk) = reply.chunk().await.map_err(|_| Error::Unreachable)? {
            if bytes.len() + chunk.len() > cap {
                return Err(Error::TooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok((url, bytes));
    }
    Err(Error::Unreachable)
}
pub async fn get(url: Url, image: bool) -> Result<(Url, Vec<u8>), Error> {
    timeout(
        Duration::from_secs(if image { 8 } else { 10 }),
        download(url, image),
    )
    .await
    .map_err(|_| Error::Timeout)?
}
pub async fn cover(raw: &str) -> Option<Vec<u8>> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    get(url, true).await.ok().map(|(_, bytes)| bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocked_before_connecting() {
        for url in [
            "http://127.1/",
            "https://169.254.169.254/",
            "https://localhost./",
            "https://secret.internal/",
            "https://0x7f000001/",
            "http://[::ffff:127.0.0.1]/",
            "https://example.com:8080/",
            "https://x@example.org/",
            "ftp://example.com",
        ] {
            assert!(host(&Url::parse(url).unwrap()).is_err(), "{url}");
        }
        let safe = "93.184.216.34:443".parse().unwrap();
        assert!(checked(vec![safe]).is_ok());
        for address in [
            "0.0.0.0:443",
            "100.64.1.1:443",
            "192.168.0.1:443",
            "[2001:db8::1]:443",
            "[fe80::1]:443",
            "[2002:abcd::1]:443",
            "[64:ff9b::1]:443",
            "[fd00::1]:443",
        ] {
            assert!(checked(vec![safe, address.parse().unwrap()]).is_err());
        }
    }
}
