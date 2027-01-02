//! Names for what differs from run to run: times, days, quarters and new ids.
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveTime, TimeDelta, Timelike, Utc};
use regex::{Captures, Regex};
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock};

/// When a situation starts, and the quarters that GitHub is asked about then.
#[derive(Clone)]
pub(super) struct Clock {
    start: DateTime<Utc>,
    /// The first moments of this quarter and of the two before it.
    earlier: DateTime<Utc>,
    previous: DateTime<Utc>,
    current: DateTime<Utc>,
}
impl Clock {
    pub(super) fn now() -> Self {
        Self::starting(Utc::now())
    }
    fn starting(now: DateTime<Utc>) -> Self {
        let mut start = DateTime::from_timestamp_millis(now.timestamp_millis()).unwrap();
        // A time on a whole minute looks like one of the calendar. GitHub says in whole seconds
        // when it takes requests again, and the program adds one. So neither this second nor
        // the next one may begin a minute.
        while matches!(start.second(), 59 | 0) {
            start -= TimeDelta::seconds(1);
        }
        let today = start.date_naive();
        let first = today.with_day(1).unwrap() - Months::new(today.month0() % 3);
        let at = |day: NaiveDate| day.and_time(NaiveTime::MIN).and_utc();
        Self {
            start,
            earlier: at(first - Months::new(6)),
            previous: at(first - Months::new(3)),
            current: at(first),
        }
    }
    /// `now-10m`, or `previous+3d02:30` for a day and time in the last quarter.
    pub(super) fn at(&self, text: &str) -> String {
        static FORM: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(now|earlier|previous|current)(?:([+-]\d+)([md]))?(?:(\d\d):(\d\d))?$")
                .unwrap()
        });
        let found = FORM.captures(text).unwrap_or_else(|| panic!("{text}"));
        let from = match &found[1] {
            "now" => self.start,
            "earlier" => self.earlier,
            "previous" => self.previous,
            _ => self.current,
        };
        let number = |n| {
            found
                .get(n)
                .map_or(0, |v| v.as_str().parse::<i64>().unwrap())
        };
        let time = TimeDelta::hours(number(4)) + TimeDelta::minutes(number(5));
        let far = match found.get(3).map(|v| v.as_str()) {
            Some("d") => TimeDelta::days(number(2)),
            _ => TimeDelta::minutes(number(2)),
        };
        (from + far + time)
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string()
    }
    pub(super) fn quarter(&self, text: &str) -> String {
        let at = match text {
            "earlier" => self.earlier,
            "previous" => self.previous,
            _ => self.current,
        };
        format!("{}Q{}", at.year(), at.month0() / 3 + 1)
    }
    /// SQL with `@now-10m` for a time and `#b2` for the id of the second project.
    pub(super) fn fill(&self, sql: &str) -> String {
        static TIME: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"@((?:now|earlier|previous|current)[-+0-9:md]*)").unwrap()
        });
        static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#([0-9a-f])(\d+)").unwrap());
        static QUARTER: LazyLock<Regex> =
            LazyLock::new(|| Regex::new("%(previous|current)").unwrap());
        let sql = TIME.replace_all(sql, |found: &Captures| self.at(&found[1]));
        let sql = QUARTER.replace_all(&sql, |found: &Captures| self.quarter(&found[1]));
        let id =
            |found: &Captures| format!("{}0000000-0000-4000-8000-{:0>12}", &found[1], &found[2]);
        ID.replace_all(&sql, id).into_owned()
    }

    fn time(&self, at: DateTime<Utc>) -> Option<String> {
        const MINUTE: i64 = 60_000_000;
        let whole = at.timestamp_micros() % MINUTE == 0;
        let near = |from: DateTime<Utc>, days| (at - from).abs() <= TimeDelta::days(days);
        for (name, next) in [("earlier", self.previous), ("previous", self.current)] {
            if at == next - TimeDelta::milliseconds(1) {
                return Some(format!("<end of the {name} quarter>"));
            }
        }
        for (name, from, days) in [
            ("previous", self.previous, 60),
            ("earlier", self.earlier, 20),
            ("current", self.current, 20),
        ] {
            if whole && near(from, days) {
                let far = at - from;
                let days = far.num_minutes().div_euclid(24 * 60);
                return Some(format!("<{name} {days:+} d {}>", at.format("%H:%M")));
            }
        }
        // Times of the clock are a little later than what they are counted from.
        let distance = (at - self.start).num_microseconds()?;
        let about = if distance % MINUTE == 0 { "" } else { "~" };
        // Access to Todoist that does not end is kept as ten years.
        (-400..3651)
            .contains(&(at - self.start).num_days())
            .then(|| format!("<now {about}{:+} min>", distance.div_euclid(MINUTE)))
    }
    fn day(&self, day: NaiveDate) -> Option<String> {
        let first = self.previous.date_naive();
        if (first - Days::new(20)..first + Days::new(61)).contains(&day) {
            return Some(format!("<previous {:+} d>", (day - first).num_days()));
        }
        let today = self.start.date_naive();
        [today, today + Days::new(1)]
            .contains(&day)
            .then(|| "<today>".into())
    }
}

#[test]
#[ignore = "runs with the others in scripts/queue-maintenance.sh"]
fn a_reset_of_github_is_named_by_the_clock_in_every_second() {
    let midnight: DateTime<Utc> = "2027-01-02T00:56:00Z".parse().unwrap();
    for millis in (0..60_000).step_by(500) {
        let clock = Clock::starting(midnight + TimeDelta::milliseconds(millis));
        let reset: DateTime<Utc> = clock.at("now+10m").parse().unwrap();
        // As the header has it, and as the program goes on with it.
        let reset = DateTime::from_timestamp(reset.timestamp(), 0).unwrap();
        let named = clock.time(reset + TimeDelta::seconds(1)).unwrap();
        assert_eq!(named, "<now ~+10 min>", "{millis} ms after the minute");
    }
}

pub(super) struct Names {
    clock: Clock,
    ids: HashMap<String, usize>,
}
impl Names {
    pub(super) fn new(clock: &Clock) -> Self {
        Self {
            clock: clock.clone(),
            ids: HashMap::new(),
        }
    }
    fn text(&self, text: &str, new: &mut dyn FnMut(&str) -> String) -> String {
        static ID: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").unwrap()
        });
        static WHEN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"\b(\d{4}-\d\d-\d\d)(?:[T ](\d\d:\d\d:\d\d(?:\.\d+)?)(?:Z|\+00(?::?00)?)?)?",
            )
            .unwrap()
        });
        let text = ID.replace_all(text, |found: &Captures| {
            let id = &found[0];
            let (kind, number) = (&id[..1], id[24..].trim_start_matches('0'));
            if id[1..24] != *"0000000-0000-4000-8000-" {
                return new(id);
            }
            let kind = match kind {
                "a" => "account",
                "b" => "project",
                "c" => "section",
                "d" => "task",
                "e" => "label",
                "f" => "filter",
                "1" => "completion",
                "2" => "view",
                "3" => "run",
                _ => "row",
            };
            format!("<{kind} {number}>")
        });
        let text = WHEN.replace_all(&text, |found: &Captures| {
            let day = found[1].parse::<NaiveDate>().ok();
            let name = day.and_then(|day| match found.get(2) {
                Some(time) => {
                    let at = day.and_time(time.as_str().parse().ok()?).and_utc();
                    self.clock.time(at)
                }
                None => self.clock.day(day),
            });
            name.unwrap_or_else(|| found[0].to_owned())
        });
        let mut text = text.into_owned();
        for name in ["earlier", "previous", "current"] {
            text = text.replace(&self.clock.quarter(name), &format!("<{name} quarter>"));
        }
        text
    }
    fn walk(&self, value: &mut Value, new: &mut dyn FnMut(&str) -> String) {
        match value {
            Value::String(text) => *text = self.text(text, new),
            Value::Array(items) => items.iter_mut().for_each(|item| self.walk(item, new)),
            Value::Object(fields) => {
                // Some keys hold an id or a quarter.
                *fields = std::mem::take(fields)
                    .into_iter()
                    .map(|(key, mut value)| {
                        self.walk(&mut value, new);
                        (self.text(&key, new), value)
                    })
                    .collect();
            }
            _ => {}
        }
    }
    /// Every new id gets a number where it is first seen.
    pub(super) fn replace(&mut self, value: &mut Value) {
        let mut ids = std::mem::take(&mut self.ids);
        self.walk(value, &mut |id| {
            let next = ids.len() + 1;
            format!("<new {}>", ids.entry(id.to_owned()).or_insert(next))
        });
        self.ids = ids;
    }
    /// In an order that does not depend on ids that nobody has seen yet.
    pub(super) fn sort(&self, rows: &mut [Value]) {
        rows.sort_by_cached_key(|row| {
            let mut row = row.clone();
            self.walk(&mut row, &mut |id| match self.ids.get(id) {
                Some(number) => format!("<new {number:0>5}>"),
                None => "<new>".into(),
            });
            row.to_string()
        });
    }
}
