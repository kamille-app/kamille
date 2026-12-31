use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Hash, PartialEq, Eq)]
pub(super) enum Bucket {
    Active(String),
    Erasure(String),
    Complete(String),
    Places(String),
    Hevy(String),
    HealthBatch(String),
    Revocation(String),
    Calendar(String),
    Copies(String),
    Read(String),
    Write(String),
    SignedOut(IpAddr),
    Session(IpAddr),
    Hook(IpAddr),
}

impl Bucket {
    fn canonical(self) -> Self {
        let network = |addr: IpAddr| match addr.to_canonical() {
            IpAddr::V6(ip) => std::net::Ipv6Addr::from(u128::from(ip) & (u128::MAX << 64)).into(),
            ip => ip,
        };
        match self {
            Self::SignedOut(ip) => Self::SignedOut(network(ip)),
            Self::Hook(ip) => Self::Hook(network(ip)),
            Self::Session(ip) => Self::Session(network(ip)),
            other => other,
        }
    }
}

#[derive(Default)]
pub(super) struct Limits(Mutex<Window>);

#[derive(Default)]
struct Window {
    buckets: HashMap<Bucket, (u16, Instant)>,
    next_sweep: Option<Instant>,
}

impl Limits {
    pub(super) fn hit(&self, key: Bucket) -> Option<u64> {
        let duration =
            Duration::from_secs(if matches!(key, Bucket::Hevy(_) | Bucket::Calendar(_)) {
                600
            } else if matches!(key, Bucket::Erasure(_)) {
                900
            } else if matches!(key, Bucket::Complete(_)) {
                3600
            } else {
                60
            });
        let max = match key {
            Bucket::Read(_) | Bucket::Session(_) => 300,
            Bucket::Hook(_) | Bucket::Write(_) | Bucket::Complete(_) => 120,
            Bucket::Places(_) => 30,
            Bucket::Hevy(_) | Bucket::Calendar(_) | Bucket::Copies(_) => 10,
            Bucket::Active(_) => 1,
            Bucket::Erasure(_) => 5,
            Bucket::SignedOut(_) | Bucket::HealthBatch(_) | Bucket::Revocation(_) => 60,
        };
        let mut window = self.0.lock().unwrap();
        let now = Instant::now();
        let key = key.canonical();
        // Bound both storage and the cost of new keys when at capacity.
        if window.next_sweep.is_none_or(|deadline| deadline <= now) {
            window.buckets.retain(|_, (_, end)| *end > now);
            window.next_sweep = Some(now + Duration::from_secs(5));
        }
        if window.buckets.len() >= 16384 && !window.buckets.contains_key(&key) {
            return Some(5);
        }
        let (hits, end) = window.buckets.entry(key).or_insert((0, now + duration));
        if *end <= now {
            *hits = 0;
            *end = now + duration;
        }
        if *hits >= max {
            return Some((*end - now).as_secs_f64().ceil() as u64);
        }
        *hits += 1;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shares_network_limits_but_separates_authenticated_reads_and_writes() {
        let limits = Limits::default();
        for _ in 0..60 {
            assert_eq!(
                limits.hit(Bucket::SignedOut("2001:db8::1".parse().unwrap())),
                None
            );
        }
        assert!(
            limits
                .hit(Bucket::SignedOut("2001:db8::2".parse().unwrap()))
                .is_some()
        );
        for _ in 0..120 {
            assert_eq!(limits.hit(Bucket::Write("a".into())), None);
        }
        assert!(limits.hit(Bucket::Write("a".into())).is_some());
        assert_eq!(limits.hit(Bucket::Read("a".into())), None);
        assert_eq!(limits.hit(Bucket::Write("b".into())), None);
    }
}
