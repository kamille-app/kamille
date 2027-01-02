//! Names for what differs from run to run: the times and the new ids.
use chrono::{DateTime, NaiveDateTime, TimeDelta, Utc};
use regex::{Captures, Regex};
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock};

/// When a situation begins. A time that it gives is a whole number of minutes away from here,
/// and no time of the clock is, because of these milliseconds.
#[derive(Clone)]
pub(super) struct Clock(DateTime<Utc>);
const QUARTER: i64 = 15 * 60;
impl Clock {
    pub(super) fn now() -> Self {
        let second = DateTime::from_timestamp(Utc::now().timestamp() - 1, 0).unwrap();
        Self(second + TimeDelta::milliseconds(123))
    }
    /// Neither the quarter of an hour nor the day has ended since.
    pub(super) fn same_quarter(&self) -> bool {
        Utc::now().timestamp() / QUARTER == self.0.timestamp() / QUARTER
    }
    pub(super) fn at(&self, distance: &str) -> String {
        let (number, unit) = distance.split_at(distance.len() - 1);
        let number = number.parse().unwrap_or_else(|_| panic!("{distance}"));
        let distance = match unit {
            "m" => TimeDelta::minutes(number),
            "h" => TimeDelta::hours(number),
            "d" => TimeDelta::days(number),
            _ => panic!("{distance}"),
        };
        let at = self.0 + distance;
        at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
    }
    /// SQL with `@-10m` for a time and `#b2` for an id.
    pub(super) fn fill(&self, sql: &str) -> String {
        static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@([+-]\d+[mhd])").unwrap());
        static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#([0-9a-f])(\d+)").unwrap());
        let sql = TIME.replace_all(sql, |found: &Captures| self.at(&found[1]));
        let id =
            |found: &Captures| format!("{}0000000-0000-4000-8000-{:0>12}", &found[1], &found[2]);
        ID.replace_all(&sql, id).into_owned()
    }
    fn given(&self, at: DateTime<Utc>) -> Option<String> {
        let distance = at - self.0;
        let seconds = distance.num_seconds();
        let whole = distance.subsec_nanos() == 0 && seconds % 60 == 0;
        (whole && seconds.abs() < 400 * 86400).then(|| format!("<start{}>", apart(seconds)))
    }
    /// When the next sync goes on after the quarter of an hour or the day in which Strava
    /// takes no more requests: with the first poll then, five minutes after an hour. In the last
    /// hour of a day both are the same, and then what is used up more tells which one it is.
    fn goes_on(&self, at: &Value, usage: &Value) -> Option<String> {
        let at = at.as_str()?.parse::<DateTime<Utc>>().ok()?.timestamp();
        let used = |window: &str| {
            let number = |name| usage[window][name].as_f64();
            Some(number("used")? / number("limit")?)
        };
        let mut windows = [(QUARTER, "quarter of an hour"), (86400, "day")];
        if used("day") > used("short") {
            windows.reverse();
        }
        let found = windows.iter().find(|(length, _)| {
            let free = (self.0.timestamp() / length + 1) * length;
            at == (free - 300 + 3599) / 3600 * 3600 + 300
        })?;
        Some(format!("<after the {}>", found.1))
    }
}
fn apart(seconds: i64) -> String {
    for (length, unit) in [(86400, "d"), (3600, "h"), (60, "min")] {
        if seconds % length == 0 && seconds != 0 {
            return format!(" {:+} {unit}", seconds / length);
        }
    }
    match seconds {
        0 => String::new(),
        _ => format!(" {seconds:+} s"),
    }
}

/// How far from now a job notes a time, in seconds.
const DISTANCES: [i64; 18] = [
    0,
    5,
    30,
    120,
    600,
    900,
    1800,
    3600,
    7200,
    21600,
    86400,
    -30,
    -600,
    -7 * 86400,
    -60 * 86400,
    2 * 86400,
    6 * 86400,
    7 * 86400,
];

pub(super) struct Names {
    clock: Clock,
    ids: HashMap<String, usize>,
    /// From when to when each job ran.
    jobs: Vec<(DateTime<Utc>, DateTime<Utc>)>,
    /// A time keeps the name that it gets after the job that noted it.
    times: HashMap<String, String>,
    /// Strava's accounts come in any order, so the first one that a job asks for is the first
    /// person.
    swapped: bool,
}
impl Names {
    /// `before` is when the request began that comes before the situation. Strava's count can
    /// still have its time.
    pub(super) fn new(clock: &Clock, before: DateTime<Utc>) -> Self {
        Self {
            clock: clock.clone(),
            ids: HashMap::new(),
            jobs: vec![(before, Utc::now())],
            times: HashMap::new(),
            swapped: false,
        }
    }
    pub(super) fn step(&mut self) {
        let now = Utc::now();
        self.jobs.push((now, now));
    }
    pub(super) fn done(&mut self, asked: &[Value]) {
        self.jobs.last_mut().unwrap().1 = Utc::now();
        let strava = |ask: &&Value| {
            ask["request"]
                .as_str()
                .unwrap_or_default()
                .contains("strava")
        };
        let first = asked.iter().find(strava).map(|ask| &ask["token"]);
        self.swapped = first.is_some_and(|token| token == "Bearer other");
    }
    fn time(&self, text: &str) -> Option<String> {
        if let Some(name) = self.times.get(text) {
            return Some(name.clone());
        }
        let plain = text.trim_end_matches("+00:00").trim_end_matches('Z');
        let at = plain.replace(' ', "T").parse::<NaiveDateTime>().ok()?;
        self.moment(at.and_utc())
    }
    fn moment(&self, at: DateTime<Utc>) -> Option<String> {
        self.clock.given(at).or_else(|| self.noted(at))
    }
    fn noted(&self, at: DateTime<Utc>) -> Option<String> {
        // Some are cut to whole seconds, or go on to the next one.
        let second = TimeDelta::seconds(1);
        self.jobs.iter().rev().find_map(|(from, to)| {
            let near = DISTANCES.iter().find(|distance| {
                let at = at - TimeDelta::seconds(**distance);
                (*from - second..=*to + second).contains(&at)
            })?;
            Some(format!("<now{}>", apart(*near)))
        })
    }
    /// Strava is asked about the second in which a time is, or the next one.
    fn second(&self, second: i64) -> Option<String> {
        let at = DateTime::from_timestamp(second, 0)?;
        let given = |second: i64| {
            self.clock
                .given(at + TimeDelta::milliseconds(second * 1000 + 123))
        };
        self.noted(at).or_else(|| given(0)).or_else(|| given(-1))
    }
    fn text(&mut self, text: &str, new: &mut dyn FnMut(&str) -> String) -> String {
        static ID: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").unwrap()
        });
        static WHEN: LazyLock<Regex> = LazyLock::new(|| {
            let time = r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|\+00:00)?";
            Regex::new(time).unwrap()
        });
        // The pictures of Strava are kept by day.
        static FOLDER: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"/\d{4}/\d\d/\d\d/").unwrap());
        let text = if self.swapped {
            swap(text)
        } else {
            text.to_owned()
        };
        let text = ID.replace_all(&text, |found: &Captures| {
            let id = &found[0];
            if id[1..24] == *"0000000-0000-4000-8000-" {
                return format!("#{}{}", &id[..1], id[24..].trim_start_matches('0'));
            }
            // This kind is made from a name, and so always the same.
            if id.as_bytes()[14] == b'5' {
                return id.to_owned();
            }
            new(id)
        });
        let text = WHEN.replace_all(&text, |found: &Captures| {
            let name = self.time(&found[0]);
            if let Some(name) = &name {
                self.times.insert(found[0].to_owned(), name.clone());
            }
            name.unwrap_or_else(|| found[0].to_owned())
        });
        FOLDER.replace_all(&text, "/<day>/").into_owned()
    }
    fn walk(&mut self, name: &str, value: &mut Value, new: &mut dyn FnMut(&str) -> String) {
        match value {
            Value::String(text) => {
                let seconds = text.parse().ok();
                let named = match (name, seconds) {
                    ("after" | "before", Some(seconds)) => self.second(seconds),
                    _ => None,
                };
                *text = named.unwrap_or_else(|| self.text(text, new));
            }
            Value::Number(_) if name == "duration_ms" => *value = "<some>".into(),
            Value::Array(items) => {
                let items = items.iter_mut();
                items.for_each(|item| self.walk(name, item, new));
            }
            Value::Object(fields) => {
                let goes_on = fields.get("continuesAt");
                let usage = fields.get("usage").unwrap_or(&Value::Null);
                if let Some(name) = goes_on.and_then(|at| self.clock.goes_on(at, usage)) {
                    fields.insert("continuesAt".into(), name.into());
                }
                // The keys can hold an id.
                let all = std::mem::take(fields).into_iter();
                *fields = all
                    .map(|(name, mut value)| {
                        self.walk(&name, &mut value, new);
                        (self.text(&name, new), value)
                    })
                    .collect();
            }
            _ => {}
        }
    }
    /// Every new id gets a number where it is first seen.
    pub(super) fn replace(&mut self, value: &mut Value) {
        let mut ids = std::mem::take(&mut self.ids);
        self.walk("", value, &mut |id| {
            let next = ids.len() + 1;
            format!("<new {}>", ids.entry(id.to_owned()).or_insert(next))
        });
        self.ids = ids;
    }
    /// In an order that does not depend on ids that nobody has seen yet.
    pub(super) fn sort(&mut self, rows: &mut [Value]) {
        let ids = std::mem::take(&mut self.ids);
        rows.sort_by_cached_key(|row| {
            let mut row = row.clone();
            self.walk("", &mut row, &mut |id| match ids.get(id) {
                Some(number) => format!("<new {number:0>5}>"),
                None => "<new>".into(),
            });
            row.to_string()
        });
        self.ids = ids;
    }
}
/// The other person in the place of the first one.
fn swap(text: &str) -> String {
    match text {
        "me" => return "other".into(),
        "other" => return "me".into(),
        _ => {}
    }
    static BOTH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("first|other|(0000000-0000-4000-8000-000000000)([01])").unwrap()
    });
    let other = |found: &Captures| match (&found[0], found.get(1)) {
        ("first", _) => "other".to_owned(),
        ("other", _) => "first".to_owned(),
        _ => format!("{}{}", &found[1], if &found[2] == "0" { "1" } else { "0" }),
    };
    BOTH.replace_all(text, other).into_owned()
}
