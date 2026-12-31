//! Resolve the socket peer first. Only configured ingress networks may
//! supply X-Real-IP, and only configured CDN networks may supply the next hop.
use axum::http::HeaderMap;
use ipnet::IpNet;
use std::{env, net::IpAddr};
use subtle::ConstantTimeEq;

pub(super) struct Proxies {
    edge: Option<String>,
    ingress: Vec<IpNet>,
    cloudflare: Vec<IpNet>,
}

fn networks(value: &str) -> Result<Vec<IpNet>, &'static str> {
    value
        .split(',')
        .map(|raw| {
            let net = raw
                .trim()
                .parse::<IpNet>()
                .map_err(|_| "invalid trusted proxy CIDR")?;
            if net.prefix_len() == 0 || net != net.trunc() {
                return Err("unsafe trusted proxy CIDR");
            }
            Ok(net)
        })
        .collect()
}

fn configured(name: &str) -> Result<Vec<IpNet>, &'static str> {
    match env::var(name) {
        Ok(value) => networks(&value),
        Err(env::VarError::NotPresent) => Ok(vec![]),
        Err(_) => Err("invalid trusted proxy configuration"),
    }
}

fn single_ip(h: &HeaderMap, key: &str) -> Option<IpAddr> {
    let mut values = h.get_all(key).iter();
    let ip = values
        .next()?
        .to_str()
        .ok()?
        .trim()
        .parse::<IpAddr>()
        .ok()?;
    values.next().is_none().then_some(ip.to_canonical())
}

impl Proxies {
    pub fn load() -> Result<Self, &'static str> {
        let ingress = configured("KAMILLE_API_TRUSTED_PROXIES")?;
        let cloudflare = configured("KAMILLE_API_CLOUDFLARE_PROXIES")?;
        if !cloudflare.is_empty() && ingress.is_empty() {
            return Err("Cloudflare ranges require a trusted ingress");
        }
        let edge = match env::var("KAMILLE_EDGE_SECRET") {
            Ok(k)
                if k.len() == 64
                    && k.bytes().all(|c| c.is_ascii_hexdigit())
                    && ingress.is_empty() =>
            {
                Some(k)
            }
            Err(env::VarError::NotPresent) => None,
            _ => return Err("invalid edge configuration"),
        };
        Ok(Self {
            edge,
            ingress,
            cloudflare,
        })
    }

    pub fn resolve(&self, peer: IpAddr, h: &HeaderMap) -> Option<IpAddr> {
        // A dedicated edge supplies the visitor IP over an authenticated hop.
        // Never fall back to a shared proxy address or client-supplied XFF.
        if let Some(key) = &self.edge {
            let mut keys = h.get_all("x-kamille-edge").iter();
            if keys.next()?.as_bytes().ct_eq(key.as_bytes()).unwrap_u8() != 1
                || keys.next().is_some()
            {
                return None;
            }
            return single_ip(h, "x-kamille-client");
        }
        let peer = peer.to_canonical();
        if !self.ingress.iter().any(|n| n.contains(&peer)) {
            return Some(peer);
        }
        let client = single_ip(h, "x-real-ip")?;
        if self.cloudflare.iter().any(|n| n.contains(&client)) {
            single_ip(h, "cf-connecting-ip")
        } else {
            Some(client)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_trust_configured_hops_and_unambiguous_addresses() {
        let proxies = Proxies {
            edge: None,
            ingress: networks("192.0.2.7/32").unwrap(),
            cloudflare: networks("2001:db8::/32").unwrap(),
        };
        let edge = "192.0.2.7".parse().unwrap();
        let client = "198.51.100.7".parse().unwrap();
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "203.0.113.2".parse().unwrap());
        h.insert("cf-connecting-ip", "::ffff:198.51.100.7".parse().unwrap());
        assert_eq!(proxies.resolve(edge, &h), None);
        h.insert("x-real-ip", "192.0.2.9".parse().unwrap());
        assert_eq!(proxies.resolve(client, &h), Some(client));
        assert_eq!(
            proxies.resolve(edge, &h),
            Some("192.0.2.9".parse().unwrap())
        );
        h.insert("x-real-ip", "2001:db8::1".parse().unwrap());
        assert_eq!(proxies.resolve(edge, &h), Some(client));
        h.append("cf-connecting-ip", "203.0.113.1".parse().unwrap());
        assert_eq!(proxies.resolve(edge, &h), None);
        for invalid in ["", "0.0.0.0/0", "::/0", "192.0.2.4/24", "bad"] {
            assert!(networks(invalid).is_err());
        }
    }
}

#[test]
fn dedicated_edge_needs_one_key_and_one_client_address() {
    let key = "f".repeat(64);
    let config = Proxies {
        edge: Some(key.clone()),
        ingress: vec![],
        cloudflare: vec![],
    };
    let peer = "192.0.2.7".parse().unwrap();
    let mut h = HeaderMap::new();
    h.insert("x-kamille-client", "198.51.100.2".parse().unwrap());
    assert_eq!(config.resolve(peer, &h), None);
    h.insert("x-kamille-edge", "a".repeat(64).parse().unwrap());
    assert_eq!(config.resolve(peer, &h), None);
    h.insert("x-kamille-edge", key.parse().unwrap());
    assert_eq!(
        config.resolve(peer, &h),
        Some("198.51.100.2".parse().unwrap())
    );
    h.append("x-kamille-client", "192.0.2.4".parse().unwrap());
    assert_eq!(config.resolve(peer, &h), None);
}
