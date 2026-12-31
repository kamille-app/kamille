use std::{
    collections::HashMap,
    mem::{Discriminant, discriminant},
    net::IpAddr,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

#[derive(Clone, Hash, PartialEq, Eq)]
pub(super) enum Bucket {
    Active(String),
    Erasure(String),
    Export(String),
    Complete(String),
    Places(String),
    Hevy(String),
    HealthBatch(String),
    Revocation(String),
    Calendar(String),
    Copies(String),
    Read(String),
    Write(String),
    /// The digest of a session token that this server signed, where the
    /// network of its visitor has no window of its own.
    SessionToken([u8; 32]),
    SignedOutToken([u8; 32]),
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
    fn network(&self) -> Option<IpAddr> {
        match self {
            Self::SignedOut(ip) | Self::Hook(ip) | Self::Session(ip) => Some(*ip),
            _ => None,
        }
    }
    /// The IPv6 /48 of a network.
    fn site(&self) -> Option<Site> {
        match self.network()? {
            IpAddr::V6(ip) => Some((u128::from(ip) >> 80) as Site),
            IpAddr::V4(_) => None,
        }
    }
}

type Site = u64;

pub(super) const EXPORTS_PER_DAY: u16 = 5;

/// Only a request with a valid session adds a key here, a few for each account.
const ACCOUNT_KEYS: usize = 65_536;
const NETWORK_KEYS: usize = 16_384;
/// An account can have many tokens, and an old one keeps its signature. They
/// have a table of their own so that they take no room from accounts.
const TOKEN_KEYS: usize = 16_384;
/// Of the keys for networks, one /48 has at most this many of its own.
const SITE_KEYS: usize = 256;

/// Accounts, networks and tokens are counted in separate tables, so that none
/// takes room from another.
pub(super) struct Limits {
    accounts: Mutex<Table>,
    networks: Mutex<Table>,
    tokens: Mutex<Table>,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            accounts: Mutex::new(Table::new(ACCOUNT_KEYS)),
            networks: Mutex::new(Table::new(NETWORK_KEYS)),
            tokens: Mutex::new(Table::new(TOKEN_KEYS)),
        }
    }
}

/// Where a request is counted. Keys without room for a window of their own
/// share one with the same limit, never another key's.
#[derive(Hash, PartialEq, Eq)]
enum Place {
    Own(Bucket),
    Site(Discriminant<Bucket>, Site),
    Shared(Discriminant<Bucket>),
}

struct Table {
    room: usize,
    windows: HashMap<Place, (u16, Instant)>,
    /// How many windows each /48 has.
    sites: HashMap<Site, usize>,
    next_sweep: Option<Instant>,
}
impl Table {
    fn new(room: usize) -> Self {
        Self {
            room,
            windows: HashMap::new(),
            sites: HashMap::new(),
            next_sweep: None,
        }
    }
    // Bound both storage and the cost of new keys when at capacity.
    fn sweep(&mut self, now: Instant) {
        if self.next_sweep.is_some_and(|deadline| deadline > now) {
            return;
        }
        self.next_sweep = Some(now + Duration::from_secs(5));
        self.windows.retain(|_, (_, end)| *end > now);
        self.sites.clear();
        for place in self.windows.keys() {
            if let Place::Own(key) = place
                && let Some(site) = key.site()
            {
                *self.sites.entry(site).or_default() += 1;
            }
        }
    }
    fn place(&self, key: Bucket) -> Place {
        let kind = discriminant(&key);
        let site = key
            .site()
            .filter(|site| self.sites.get(site).is_some_and(|n| *n >= SITE_KEYS));
        let own = Place::Own(key);
        if self.windows.contains_key(&own) {
            return own;
        }
        let place = site.map_or(own, |site| Place::Site(kind, site));
        if self.windows.len() < self.room || self.windows.contains_key(&place) {
            place
        } else {
            Place::Shared(kind)
        }
    }
    fn hit(&mut self, place: Place, now: Instant, duration: Duration, max: u16) -> Option<u64> {
        if let Place::Own(key) = &place
            && let Some(site) = key.site()
            && !self.windows.contains_key(&place)
        {
            *self.sites.entry(site).or_default() += 1;
        }
        let (hits, end) = self.windows.entry(place).or_insert((0, now + duration));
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

impl Limits {
    pub(super) fn hit(&self, key: Bucket) -> Option<u64> {
        self.hit_at(key, Instant::now())
    }
    /// Some requests are counted per network before it is known who asks.
    /// Where a network has no window of its own, a visitor with a token that
    /// this server signed is counted by that instead.
    pub(super) fn hit_visitor(
        &self,
        key: Bucket,
        token: impl FnOnce() -> Option<[u8; 32]>,
    ) -> Option<u64> {
        let now = Instant::now();
        // Check the token only when it is needed, and without holding a table.
        if !self.has_own_window(key.clone(), now)
            && let Some(token) = token()
        {
            let key = match key {
                Bucket::Session(_) => Bucket::SessionToken(token),
                _ => Bucket::SignedOutToken(token),
            };
            return self.hit_at(key, now);
        }
        self.hit_at(key, now)
    }
    fn table(&self, key: &Bucket) -> MutexGuard<'_, Table> {
        let table = match key {
            Bucket::SignedOut(_) | Bucket::Session(_) | Bucket::Hook(_) => &self.networks,
            Bucket::SessionToken(_) | Bucket::SignedOutToken(_) => &self.tokens,
            _ => &self.accounts,
        };
        table.lock().unwrap()
    }
    /// Whether a key has a window of its own, or room for one.
    fn has_own_window(&self, key: Bucket, now: Instant) -> bool {
        let key = key.canonical();
        let mut table = self.table(&key);
        table.sweep(now);
        matches!(table.place(key), Place::Own(_))
    }
    fn hit_at(&self, key: Bucket, now: Instant) -> Option<u64> {
        let duration =
            Duration::from_secs(if matches!(key, Bucket::Hevy(_) | Bucket::Calendar(_)) {
                600
            } else if matches!(key, Bucket::Erasure(_)) {
                900
            } else if matches!(key, Bucket::Complete(_)) {
                3600
            } else if matches!(key, Bucket::Export(_)) {
                86_400
            } else {
                60
            });
        let max = match key {
            Bucket::Read(_) | Bucket::Session(_) | Bucket::SessionToken(_) => 300,
            Bucket::Hook(_) | Bucket::Write(_) | Bucket::Complete(_) => 120,
            Bucket::Places(_) => 30,
            Bucket::Hevy(_) | Bucket::Calendar(_) | Bucket::Copies(_) => 10,
            Bucket::Active(_) => 1,
            Bucket::Erasure(_) => 5,
            Bucket::Export(_) => EXPORTS_PER_DAY,
            Bucket::SignedOut(_)
            | Bucket::SignedOutToken(_)
            | Bucket::HealthBatch(_)
            | Bucket::Revocation(_) => 60,
        };
        let key = key.canonical();
        let mut table = self.table(&key);
        table.sweep(now);
        let place = table.place(key);
        table.hit(place, now, duration, max)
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

    fn v4(n: usize) -> IpAddr {
        std::net::Ipv4Addr::from(0x0a00_0000 + n as u32).into()
    }
    fn v6(site: u16, network: usize) -> IpAddr {
        format!("2001:db8:{site:x}:{network:x}::1").parse().unwrap()
    }
    fn windows(table: &Mutex<Table>) -> usize {
        table.lock().unwrap().windows.len()
    }

    #[test]
    fn accounts_and_networks_do_not_share_room() {
        let limits = Limits::default();
        for n in 0..NETWORK_KEYS {
            assert_eq!(limits.hit(Bucket::Session(v4(n))), None);
        }
        // More networks share one window for each kind of request.
        for n in 0..300 {
            assert_eq!(limits.hit(Bucket::Session(v4(NETWORK_KEYS + n))), None);
        }
        let late = v4(NETWORK_KEYS + 300);
        assert!(limits.hit(Bucket::Session(late)).is_some_and(|s| s <= 60));
        assert_eq!(limits.hit(Bucket::SignedOut(late)), None);
        assert_eq!(windows(&limits.networks), NETWORK_KEYS + 2);
        // A network with a window of its own keeps it.
        for _ in 1..300 {
            assert_eq!(limits.hit(Bucket::Session(v4(0))), None);
        }
        assert!(limits.hit(Bucket::Session(v4(0))).is_some());
        // An account is not affected, and nor is a visitor with a session.
        assert_eq!(limits.hit(Bucket::Read("new".into())), None);
        assert_eq!(limits.hit(Bucket::Write("new".into())), None);
        for _ in 0..300 {
            assert_eq!(
                limits.hit_visitor(Bucket::Session(late), || Some([1; 32])),
                None
            );
        }
        assert!(
            limits
                .hit_visitor(Bucket::Session(late), || Some([1; 32]))
                .is_some()
        );
        assert_eq!(
            limits.hit_visitor(Bucket::Session(late), || Some([2; 32])),
            None
        );
        assert!(limits.hit_visitor(Bucket::Session(late), || None).is_some());
    }

    #[test]
    fn a_token_does_not_replace_the_window_of_a_network() {
        let limits = Limits::default();
        for _ in 0..300 {
            assert_eq!(
                limits.hit_visitor(Bucket::Session(v4(0)), || Some([1; 32])),
                None
            );
        }
        assert!(
            limits
                .hit_visitor(Bucket::Session(v4(0)), || Some([1; 32]))
                .is_some()
        );
        assert_eq!(windows(&limits.tokens), 0);
    }

    #[test]
    fn tokens_take_no_room_from_accounts() {
        let limits = Limits::default();
        for network in 0..SITE_KEYS {
            assert_eq!(limits.hit(Bucket::Session(v6(1, network))), None);
        }
        // One more network of that site, with one token after another.
        let visit = |n: usize| {
            let mut token = [0; 32];
            token[..8].copy_from_slice(&n.to_le_bytes());
            limits.hit_visitor(Bucket::Session(v6(1, SITE_KEYS)), || Some(token))
        };
        for n in 0..TOKEN_KEYS + 300 {
            assert_eq!(visit(n), None);
        }
        assert!(visit(TOKEN_KEYS + 300).is_some_and(|s| s <= 60));
        assert_eq!(windows(&limits.tokens), TOKEN_KEYS + 1);
        // A token with a window of its own keeps it.
        assert_eq!(visit(0), None);
        assert_eq!(windows(&limits.accounts), 0);
        for user in ["a", "b"] {
            assert_eq!(limits.hit(Bucket::Read(user.into())), None);
            assert_eq!(limits.hit(Bucket::Write(user.into())), None);
        }
    }

    #[test]
    fn a_site_has_a_part_of_the_room() {
        let limits = Limits::default();
        let start = Instant::now();
        let hit = |ip, now| limits.hit_at(Bucket::SignedOut(ip), now);
        for network in 0..SITE_KEYS {
            assert_eq!(hit(v6(1, network), start), None);
        }
        // The rest of it shares one window with the usual limit.
        for network in 0..60 {
            assert_eq!(hit(v6(1, SITE_KEYS + network), start), None);
        }
        assert_eq!(hit(v6(1, 1000), start), Some(60));
        assert_eq!(windows(&limits.networks), SITE_KEYS + 1);
        assert_eq!(hit(v6(1, 0), start), None);
        assert_eq!(hit(v6(2, 0), start), None);
        assert_eq!(hit(v4(0), start), None);
        // Windows that ended make room again.
        let later = start + Duration::from_secs(61);
        for network in 0..SITE_KEYS {
            assert_eq!(hit(v6(1, 1000 + network), later), None);
        }
        assert_eq!(windows(&limits.networks), SITE_KEYS);
    }

    #[test]
    fn storage_is_bounded() {
        let limits = Limits::default();
        for n in 0..ACCOUNT_KEYS + 100 {
            limits.hit(Bucket::Read(n.to_string()));
        }
        assert_eq!(windows(&limits.accounts), ACCOUNT_KEYS + 1);
        for site in 0..200 {
            for network in 0..SITE_KEYS + 1 {
                limits.hit(Bucket::Session(v6(site, network)));
            }
        }
        assert_eq!(windows(&limits.networks), NETWORK_KEYS + 1);
        assert!(limits.networks.lock().unwrap().sites.len() <= NETWORK_KEYS);
        // A window and its key, without the text of an account ID.
        assert!(size_of::<(Place, (u16, Instant))>() <= 72);
    }
}
