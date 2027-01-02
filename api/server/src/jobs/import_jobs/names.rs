//! Names for what differs from run to run: the times and the new ids.
use bullmq::Job;
use chrono::{DateTime, NaiveDateTime, TimeDelta, Utc};
use regex::{Captures, Regex};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::LazyLock};

/// When a situation begins. A time that it gives is a whole number of minutes away from here,
/// and no time of the clock is, because of these milliseconds.
#[derive(Clone)]
pub(super) struct Clock(DateTime<Utc>);
impl Clock {
    pub(super) fn now() -> Self {
        let second = DateTime::from_timestamp(Utc::now().timestamp() - 1, 0).unwrap();
        Self(second + TimeDelta::milliseconds(123))
    }
    fn at(&self, distance: &str) -> String {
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
        static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@([+-]\d+[mhd])\b").unwrap());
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

pub(super) struct Names {
    clock: Clock,
    ids: HashMap<String, usize>,
    /// From when to when each step ran.
    steps: Vec<(DateTime<Utc>, DateTime<Utc>)>,
    /// A time keeps the name that it gets after the step that noted it.
    times: HashMap<String, String>,
}
impl Names {
    pub(super) fn new(clock: &Clock) -> Self {
        Self {
            clock: clock.clone(),
            ids: HashMap::new(),
            steps: vec![],
            times: HashMap::new(),
        }
    }
    pub(super) fn step(&mut self) {
        let now = Utc::now();
        self.steps.push((now, now));
    }
    pub(super) fn done(&mut self) {
        self.steps.last_mut().unwrap().1 = Utc::now();
    }
    /// What the queue knows of a job.
    pub(super) fn job(&self, job: &Job) -> Value {
        let options = job.opts();
        let mut shown = json!({"name":job.name(),"data":job.data(),"attempts":options.attempts,
            "backoff":options.backoff,"keep":[options.remove_on_complete,options.remove_on_fail]});
        // The queue counts the others.
        if job.id().contains('-') {
            shown["id"] = json!(job.id());
        }
        // It waits until a film is free again ten minutes after another process took it.
        let wait = i64::try_from(job.delay()).unwrap();
        let (from, to) = self.steps.last().unwrap();
        let free = (1..=10).find(|minutes| {
            let wait = TimeDelta::milliseconds(wait);
            let at = self.clock.0 + TimeDelta::minutes(*minutes);
            (at - *to..=at - *from + TimeDelta::milliseconds(2)).contains(&wait)
        });
        shown["delay"] = match free {
            _ if wait < 2000 => json!(format!("{wait} ms")),
            Some(minutes) => json!(format!("until <start {minutes:+} min>")),
            None => json!(format!("{wait} ms, which fits no film")),
        };
        shown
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
        self.clock.given(at).or_else(|| {
            let edge = TimeDelta::milliseconds(1);
            self.steps.iter().rev().find_map(|(from, to)| {
                // The second one is how long the pump has for an import that it took.
                let near = [0, 45].into_iter().find(|distance| {
                    let at = at - TimeDelta::seconds(*distance);
                    (*from - edge..=*to + edge).contains(&at)
                })?;
                Some(format!("<now{}>", apart(near)))
            })
        })
    }
    fn text(&mut self, text: &str, new: &mut dyn FnMut(&str) -> String) -> String {
        static ID: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").unwrap()
        });
        static WHEN: LazyLock<Regex> = LazyLock::new(|| {
            let time = r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|\+00:00)?";
            Regex::new(time).unwrap()
        });
        let text = ID.replace_all(text, |found: &Captures| {
            let id = &found[0];
            if id[1..24] == *"0000000-0000-4000-8000-" {
                return format!("#{}{}", &id[..1], id[24..].trim_start_matches('0'));
            }
            new(id)
        });
        WHEN.replace_all(&text, |found: &Captures| {
            let name = self.time(&found[0]);
            if let Some(name) = &name {
                self.times.insert(found[0].to_owned(), name.clone());
            }
            name.unwrap_or_else(|| found[0].to_owned())
        })
        .into_owned()
    }
    fn walk(&mut self, name: &str, value: &mut Value, new: &mut dyn FnMut(&str) -> String) {
        match value {
            Value::String(text) => *text = self.text(text, new),
            // When the notice was made, for the phone.
            Value::Number(at) if name == "at" => {
                let at = DateTime::from_timestamp_millis(at.as_i64().unwrap()).unwrap();
                *value = self.moment(at).unwrap_or_else(|| at.to_string()).into();
            }
            // It grows by a little every second.
            Value::Number(left) if name == "remaining" => {
                *value = (left.as_f64().unwrap().round() as i64).into();
            }
            Value::Array(items) => {
                if items.len() > super::WHOLE {
                    let (count, last) = (items.len(), items.pop().unwrap());
                    items.truncate(1);
                    items.extend([json!(format!("{} more", count - 2)), last]);
                }
                let items = items.iter_mut();
                items.for_each(|item| self.walk(name, item, new));
            }
            Value::Object(fields) => {
                let fields = fields.iter_mut();
                fields.for_each(|(name, value)| self.walk(name, value, new));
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
