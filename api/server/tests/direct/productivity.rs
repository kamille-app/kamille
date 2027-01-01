//! What the stored answers of tasks, Todoist and GitHub have in common: names for what
//! depends on the day, and a short way to write the ids of a fixture.
use super::{Answers, RequestBuilder};
use crate::direct_sharing::{Person, Way, body};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Days, NaiveDate, SecondsFormat, TimeDelta, Utc, Weekday};
use regex::{Captures, Regex};
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, RwLock},
};

/// The first characters of the ids in the fixtures. `TASK3` is the third task.
const IDS: [(&str, &str); 7] = [
    ("PROJECT", "71"),
    ("SECTION", "72"),
    ("TASK", "73"),
    ("LABEL", "74"),
    ("FILTER", "75"),
    ("DONE", "76"),
    ("NOTE", "77"),
];

/// What a run of a test knows, and the stored file does not.
#[derive(Clone)]
pub struct Day {
    pub today: NaiveDate,
    /// What the distance of a day is counted from.
    word: &'static str,
    zone: String,
    start: DateTime<Utc>,
}
static DAY: RwLock<Option<Day>> = RwLock::new(None);
/// The rows that are already in the stored file, by their id and the names of their fields.
static SHOWN: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(Mutex::default);
/// The ids of those rows, in the order in which they came.
static FIRST: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Mutex::default);

impl Day {
    /// The day of the fixture is the one that the account has in its own zone.
    pub async fn of(person: &Person<'_>) -> Self {
        let start = Utc::now() - TimeDelta::seconds(5);
        let today = body(person.get(Way::App, "tasks/today"), 200).await;
        let text = |key: &str| today[key].as_str().unwrap().to_owned();
        let day = Self {
            today: text("today").parse().unwrap(),
            word: "today",
            zone: text("timeZone"),
            start,
        };
        assert_ne!(day.zone, "UTC", "the fixture has a zone with another day");
        *DAY.write().unwrap() = Some(day.clone());
        SHOWN.lock().unwrap().clear();
        FIRST.lock().unwrap().clear();
        day
    }

    fn monday(&self) -> NaiveDate {
        self.today.week(Weekday::Mon).first_day()
    }

    /// Puts ids and days in a path or a body. `OWN3` is an id that only this person uses,
    /// `TODAY+2` is the day after tomorrow, and `MONDAY-7` the start of the last week.
    pub fn fill(&self, person: usize, text: &str) -> String {
        static WORD: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"\b(?:(PROJECT|SECTION|TASK|LABEL|FILTER|DONE|NOTE|OWN)(\d+)|(TODAY|MONDAY)([+-]\d+)?)\b")
                .unwrap()
        });
        let fill = |found: &Captures| {
            let Some(kind) = found.get(1) else {
                let days = found.get(4).map_or(0, |n| n.as_str().parse().unwrap());
                let from = if &found[3] == "TODAY" {
                    self.today
                } else {
                    self.monday()
                };
                return (from + TimeDelta::days(days)).to_string();
            };
            let known = IDS.iter().find(|(name, _)| *name == kind.as_str());
            let prefix = known.map_or_else(|| format!("7e{person}"), |(_, n)| n.to_string());
            let number: u32 = found[2].parse().unwrap();
            format!("{prefix:0<8}-0000-4000-8000-{number:012}")
        };
        WORD.replace_all(text, fill).into_owned()
    }
}

/// One change, for everybody. The number is that of the `Idempotency-Key`.
pub type Step = (Way, Method, &'static str, Option<u32>, Value);

/// Everybody sends each change, before the next one. Unlike in `Answers::writes`, the
/// path and the body can have the words of `Day::fill`, which are stored as they are.
pub async fn send(answers: &mut Answers<'_>, people: &[&Person<'_>], day: &Day, steps: Vec<Step>) {
    for step in steps {
        for (number, person) in people.iter().enumerate() {
            let (way, method, path, key, sent) = step.clone();
            let filled = |text: &str| day.fill(number + 1, text);
            let body = serde_json::from_str(&filled(&sent.to_string())).unwrap();
            let request = person.send(way, method.clone(), &filled(path), body);
            // `send` adds a key of its own, and this needs these or none.
            let (client, request) = request.build_split();
            let mut request = request.unwrap();
            request.headers_mut().remove("idempotency-key");
            if let Some(key) = key {
                let key = format!("7f000000-0000-4000-8000-{key:012}");
                let key = key.parse().unwrap();
                request.headers_mut().insert("idempotency-key", key);
            }
            let request = RequestBuilder::from_parts(client, request);
            let key = key.map_or_else(String::new, |key| format!(" (key {key})"));
            let url = Answers::url(way, path);
            let sent = if sent.is_null() {
                String::new()
            } else {
                format!(" {sent}")
            };
            answers
                .add(format!("{} {method} {url}{sent}{key}", person.id), request)
                .await;
        }
    }
}

/// What happened besides an answer, such as a request to another service.
pub fn note(answers: &mut Answers<'_>, what: &str, mut value: Value) {
    (answers.prepare)(&mut value);
    answers.names.replace(&mut value);
    answers.found.push(json!({ what: value }));
}

/// The same for what is about weeks. Their days are counted from the Monday of this one,
/// so that the stored file is the same on every day of the week.
pub fn note_weeks(answers: &mut Answers<'_>, what: &str, value: Value) {
    let before = DAY.read().unwrap().clone().unwrap();
    *DAY.write().unwrap() = Some(Day {
        today: before.monday(),
        word: "monday",
        ..before.clone()
    });
    note(answers, what, value);
    *DAY.write().unwrap() = Some(before);
}

/// Names the days, the times and the ids of this run, opens the cursors of the lists, and
/// says of a row that is as it was in an earlier answer just that.
pub fn prepare(body: &mut Value) {
    let mut day = DAY.read().unwrap().clone().unwrap();
    let date = |text: &Value| {
        text.as_str()
            .and_then(|text| text.parse::<NaiveDate>().ok())
    };
    // Of the goals for a week only those of the tasks are from here. Their weeks start
    // on a Monday, whatever day it is.
    if let Some(tasks) = body.pointer_mut("/goals/tasks").map(Value::take) {
        *body = json!({"week":body["week"],"tasks":tasks});
        day.today = date(&body["week"]).unwrap();
        day.word = "monday";
    }
    // An account without a zone has the day of UTC, and so a `today` of its own.
    if let Some(own) = date(&body["today"])
        && (own - day.today).num_days().abs() <= 2
    {
        day.today = own;
    }
    sort(body);
    shorten(body);
    name(body, &day);
}

/// Most answers have tasks that an earlier one had too. A row is shown again when
/// anything in it is another.
fn shorten(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(shorten),
        Value::Object(fields) => {
            let text = |key: &str| fields.get(key).and_then(Value::as_str);
            let view = || Some([text("view")?, text("viewId").unwrap_or_default()].join(" "));
            let id = text("id").or(text("viewKey")).map(str::to_owned);
            if let Some(id) = id.or_else(view)
                && fields.len() > 4
            {
                let mut first = FIRST.lock().unwrap();
                let next = first.len();
                first.entry(id.clone()).or_insert(next);
                let names: Vec<_> = fields.keys().map(String::as_str).collect();
                let key = format!("{id} {}", names.join(" "));
                let row = Value::Object(fields.clone());
                let before = SHOWN.lock().unwrap().insert(key, row.clone());
                if before == Some(row) {
                    *value = json!({"as before": id});
                }
                return;
            }
            fields.values_mut().for_each(shorten);
        }
        _ => {}
    }
}

/// The lists that the product returns without an order, or in that of a random id.
fn sort(body: &mut Value) {
    if let Some(views) = body.get_mut("viewOptions").and_then(Value::as_array_mut) {
        views.sort_by_key(|view| view["viewKey"].as_str().unwrap().to_owned());
    }
    // The places in this map are those of random ids.
    if let Some(open) = body.pointer_mut("/counts/openByProject")
        && let Some(counts) = open.as_object()
    {
        let mut rows: Vec<_> = counts.iter().map(|(id, n)| (own(id), n, id)).collect();
        rows.sort_by_key(|(name, n, _)| (name.is_none(), name.clone(), n.as_i64()));
        *open = rows
            .into_iter()
            .map(|(_, open, id)| json!({"project":id,"open":open}))
            .collect();
    }
    if body["deleted"].is_object() && body["reset"].is_boolean() {
        let first = FIRST.lock().unwrap();
        for ids in body["deleted"].as_object_mut().unwrap().values_mut() {
            let place = |id: &Value| first.get(id.as_str().unwrap()).copied();
            ids.as_array_mut()
                .unwrap()
                .sort_by_key(|id| (place(id).is_none(), place(id), id.to_string()));
        }
        for list in body.as_object_mut().unwrap().values_mut() {
            if let Some(list) = list.as_array_mut() {
                let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_owned();
                list.sort_by_key(|row| {
                    let made = text(row, "createdAt");
                    (made, text(row, "title"), text(row, "name"))
                });
            }
        }
    }
}

fn name(value: &mut Value, day: &Day) {
    match value {
        Value::String(text) => match opened(text) {
            Some(mut cursor) => {
                name(&mut cursor, day);
                *value = json!({ "cursor": cursor });
            }
            None => *text = named(text, day),
        },
        Value::Number(number) => {
            let start = day.start.timestamp_millis();
            if number
                .as_i64()
                .is_some_and(|at| (start..start + 7_200_000).contains(&at))
            {
                *value = json!({"milliseconds":"<now>"});
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| name(item, day)),
        Value::Object(fields) => {
            for (key, field) in fields {
                // An error can have a day as an example, which is always the same one.
                if !matches!(
                    (key.as_str(), &*field),
                    ("message" | "error", Value::String(_))
                ) {
                    name(field, day);
                }
            }
        }
        _ => {}
    }
}

/// The word that `Day::fill` has for an id.
fn own(id: &str) -> Option<String> {
    let id = id.strip_prefix('7')?;
    let (kind, number) = id.split_once("-0000-4000-8000-")?;
    let number: u32 = number.parse().ok()?;
    if kind.starts_with('e') {
        return Some(format!("OWN{number}"));
    }
    let known = IDS.iter().find(|(_, n)| format!("{n:0<8}")[1..] == *kind);
    known.map(|(name, _)| format!("{name}{number}"))
}

fn named(text: &str, day: &Day) -> String {
    static ID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"7[0-9a-f]{7}-0000-4000-8000-\d{12}").unwrap());
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\d{4}-\d\d-\d\d([ T]\d\d:\d\d:\d\d(\.\d+)?(Z|[+-]\d\d:\d\d)?)?").unwrap()
    });
    let text = ID.replace_all(text, |found: &Captures| {
        own(&found[0]).unwrap_or_else(|| found[0].to_owned())
    });
    let named = DATE.replace_all(&text, |found: &Captures| {
        let all = &found[0];
        if found.get(1).is_some() {
            // In a cursor a time is written as in the database.
            let end = if found.get(3).is_some() { "" } else { "Z" };
            let at: DateTime<Utc> = format!("{}{end}", all.replace(' ', "T")).parse().unwrap();
            // The tools write a time in the zone of the account, which is one of two.
            let local = found.get(3).is_some_and(|zone| zone.as_str() != "Z");
            return if at >= day.start && at < day.start + Days::new(1) {
                format!("<now>{}", if local { " in <zone>" } else { "" })
            } else if local {
                let at = at.to_rfc3339_opts(SecondsFormat::Millis, true);
                format!("{at} in <zone>")
            } else if at > day.start - Days::new(30) {
                at.to_rfc3339_opts(SecondsFormat::Millis, true)
            } else {
                all.to_owned()
            };
        }
        match all
            .parse::<NaiveDate>()
            .map(|at| (at - day.today).num_days())
        {
            Ok(0) => format!("<{}>", day.word),
            Ok(days) if days.abs() < 200 => format!("<{} {days:+}>", day.word),
            _ => all.to_owned(),
        }
    });
    named.replace(&day.zone, "<zone>")
}

/// A cursor is a list in Base64. What the next page needs stays, and what every run has
/// another value for gets a name.
fn opened(text: &str) -> Option<Value> {
    let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
    let mut parts: Vec<Value> = serde_json::from_slice(&bytes).ok()?;
    let list = parts.first()?.as_str()?.to_owned();
    match list.as_str() {
        // The list, the account, the installation, then twice a time with a snapshot.
        "tasks-sync" => {
            for (place, part) in parts.iter_mut().enumerate().skip(1) {
                if place < 7 && !part.is_null() {
                    *part =
                        json!(["", "account", "run", "since", "snapshot", "at", "snapshot"][place]);
                }
            }
        }
        "task-changes" => parts[1] = json!("account"),
        _ => {}
    }
    Some(Value::Array(parts))
}

#[test]
fn a_day_gets_a_name_from_its_distance() {
    let day = Day {
        today: "2027-01-02".parse().unwrap(),
        word: "today",
        zone: "Etc/GMT-14".into(),
        start: "2027-01-01T12:00:00Z".parse().unwrap(),
    };
    let filled = day.fill(2, "TASK3 TODAY-2 TODAY OWN12 TASKS");
    let ids = ["73000000", "7e200000"].map(|id| format!("{id}-0000-4000-8000-0000000000"));
    assert_eq!(
        filled,
        format!("{}03 2026-12-31 2027-01-02 {}12 TASKS", ids[0], ids[1])
    );
    let cursor = URL_SAFE_NO_PAD.encode(r#"["task-changes","abc",7]"#);
    let mut body = json!({
        "due": "2027-01-05 09:00", "zone": "Etc/GMT-14", "far": "2090-01-01", "cursor": cursor,
        "times": ["2027-01-01T12:00:00.123Z", "2027-01-01T11:00:00.000Z"],
    });
    name(&mut body, &day);
    assert_eq!(
        body,
        json!({
            "due": "<today +3> 09:00", "zone": "<zone>", "far": "2090-01-01",
            "cursor": {"cursor":["task-changes","account",7]},
            "times": ["<now>", "2027-01-01T11:00:00.000Z"],
        })
    );
}
