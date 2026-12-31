//! Strava returns app-wide counts for two fixed UTC windows. Keep one meter
//! across manual and scheduled runs, including calls without rate headers.
use super::*;
use reqwest::header::HeaderMap;
use std::sync::Mutex;

#[derive(Clone, Copy)]
struct Meter {
    used: [i64; 2],
    limit: [i64; 2],
    at: i64,
    reported: bool,
}
const WINDOWS: [i64; 2] = [900, 86400];
static USAGE: Mutex<Meter> = Mutex::new(Meter {
    used: [0; 2],
    limit: [100, 1000],
    at: 0,
    reported: false,
});
fn now() -> i64 {
    Utc::now().timestamp()
}
fn iso(sec: i64) -> String {
    DateTime::from_timestamp(sec, 0)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
impl Meter {
    fn roll(&mut self, t: i64) {
        for (i, length) in WINDOWS.iter().enumerate() {
            if self.at / length != t / length {
                self.used[i] = 0
            }
        }
        self.at = t
    }
    fn sample(&mut self, h: &HeaderMap) {
        let pair = |key: String| -> Option<[i64; 2]> {
            let (x, y) = h.get(key)?.to_str().ok()?.split_once(',')?;
            let p = [x.trim().parse().ok()?, y.trim().parse().ok()?];
            p.iter().all(|v| *v >= 0).then_some(p)
        };
        for name in ["x-readratelimit", "x-ratelimit"] {
            if let (Some(limit), Some(used)) =
                (pair(format!("{name}-limit")), pair(format!("{name}-usage")))
            {
                self.limit = limit;
                self.used = used;
                self.reported = true;
                break;
            }
        }
    }
    fn room(&self, share: i64) -> bool {
        (0..2).all(|i| self.limit[i].saturating_mul(share) / 100 > self.used[i])
    }
}
pub fn room(share: i64) -> bool {
    let mut m = USAGE.lock().unwrap();
    m.roll(now());
    m.room(share)
}
pub fn count() {
    let mut m = USAGE.lock().unwrap();
    m.roll(now());
    for n in &mut m.used {
        *n = n.saturating_add(1)
    }
}
pub fn sample(h: &HeaderMap) {
    USAGE.lock().unwrap().sample(h)
}
pub fn usage() -> Option<Value> {
    let m = *USAGE.lock().unwrap();
    let window = |i: usize| json!({"used":m.used[i],"limit":m.limit[i]});
    m.reported
        .then(|| json!({"short":window(0),"day":window(1),"at":iso(m.at)}))
}
pub fn next(share: i64) -> String {
    let m = *USAGE.lock().unwrap();
    let t = now();
    let len = if m.used[1] >= m.limit[1].saturating_mul(share) / 100 {
        86400
    } else {
        900
    };
    let free = (t / len + 1) * len;
    let tick = (free / 3600) * 3600 + 300;
    iso(if tick < free { tick + 3600 } else { tick })
}
#[test]
fn prefer_read_limits_and_expire_each_window_separately() {
    let mut m = Meter {
        used: [0; 2],
        limit: [1; 2],
        at: 100,
        reported: false,
    };
    let mut h = HeaderMap::new();
    h.insert("x-readratelimit-usage", "51, 480".parse().unwrap());
    h.insert("x-readratelimit-limit", "100, 1000".parse().unwrap());
    h.insert("x-ratelimit-usage", "1,2".parse().unwrap());
    h.insert("x-ratelimit-limit", "200,2000".parse().unwrap());
    m.sample(&h);
    assert!(!m.room(50) && m.room(80));
    m.roll(999);
    assert!(m.room(50));
    assert_eq!(m.used, [0, 480]);
    m.roll(86400);
    assert_eq!(m.used, [0, 0]);
}
