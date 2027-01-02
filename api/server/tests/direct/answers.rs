//! Stores every answer of a feature whole, so that a move of its code shows any
//! difference. "How to move a feature" in docs/architecture.md says what such a test
//! should ask for, and `music_answers.rs` is an example.
//!
//! A feature has three files here: `NAME_answers.sql` with its own accounts, which
//! `api/parity/ci.sh` loads, `NAME_answers.rs` with one test, and `NAME_answers.json`
//! with the answers.
use super::{
    Server, URL, client, database,
    direct_sharing::{Person, Way},
    start_behind,
};
use chrono::{DateTime, Utc};
use regex::{Captures, Regex};
use reqwest::{Client, Method, RequestBuilder, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Mutex,
};
use uuid::Uuid;

// One line for each feature, below its name. The names stay, so that two people can add
// theirs at the same time.

// music
#[path = "music_answers.rs"]
mod music;

// connections
#[path = "connections_answers.rs"]
mod connections;

// books
#[path = "books_answers.rs"]
mod books;

// watching
#[path = "watching_answers.rs"]
mod watching;
#[path = "watching_tools_answers.rs"]
mod watching_tools;

// imports
#[path = "imports_answers.rs"]
mod imports;

// social
#[path = "social_answers.rs"]
mod social;

// health
#[path = "health_answers.rs"]
mod health;
#[path = "private_log_answers.rs"]
mod private_log;

// fitness
#[path = "fitness_answers.rs"]
mod fitness;
#[path = "fitness_tools_answers.rs"]
mod fitness_tools;
#[path = "live_workout_answers.rs"]
mod live_workout;

// nutrition
#[path = "nutrition_answers.rs"]
mod nutrition;
#[path = "nutrition_gaps_answers.rs"]
mod nutrition_gaps;
#[path = "nutrition_plan_answers.rs"]
mod nutrition_plan;
#[path = "nutrition_tools_answers.rs"]
mod nutrition_tools;
#[path = "recipes_answers.rs"]
mod recipes;

// productivity
#[path = "github_answers.rs"]
mod github;
#[path = "productivity.rs"]
mod productivity;
#[path = "task_tools_answers.rs"]
mod task_tools;
#[path = "tasks_answers.rs"]
mod tasks;
#[path = "todoist_answers.rs"]
mod todoist;

// identity

/// A fixture puts this text where no answer may show it.
const SECRET: &str = "never-return";

/// Headers that nearly every answer has. Where one has another value, it is stored.
const EVERYWHERE: [(&str, &str); 3] = [
    ("cache-control", "private, no-store"),
    ("referrer-policy", "no-referrer"),
    ("x-content-type-options", "nosniff"),
];

/// A server of its own, and a pool that may prepare a sign-in.
pub struct Setup {
    pub client: Client,
    pub auth: PgPool,
    _server: Server,
}
impl Setup {
    pub async fn new() -> Self {
        Self::start(None).await
    }
    /// The same, whose requests to other hosts all go to this address.
    pub async fn behind(proxy: &str) -> Self {
        Self::start(Some(proxy)).await
    }
    async fn start(proxy: Option<&str>) -> Self {
        let client = client();
        let auth = database("auth", "AUTH_PARITY_DB_PASSWORD");
        let server = start_behind(&client, &auth, false, proxy).await;
        let auth = PgPool::connect(&auth).await.unwrap();
        Self {
            client,
            auth,
            _server: server,
        }
    }
}

/// What differs from run to run gets a name.
struct Names {
    /// Every time in the fixture has a fixed distance to this one.
    newest: DateTime<Utc>,
    /// The fixture, which has every id that is not new.
    fixture: &'static str,
    new: HashMap<Uuid, usize>,
    time: Regex,
    id: Regex,
}
impl Names {
    fn new(newest: DateTime<Utc>, fixture: &'static str) -> Self {
        let time = r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z";
        let id = r"[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}";
        Self {
            newest,
            fixture,
            new: HashMap::new(),
            time: Regex::new(time).unwrap(),
            id: Regex::new(id).unwrap(),
        }
    }
    /// Only the fixture has times whole minutes apart. It also has fixed dates.
    fn time(&self, at: i64) -> Option<String> {
        let distance = at - self.newest.timestamp_millis();
        let minutes = distance / 60_000;
        (distance % 60_000 == 0 && minutes.abs() < 90 * 24 * 60)
            .then(|| format!("<newest {minutes:+} min>"))
    }
    fn text(&mut self, text: &str) -> String {
        let named = self.time.replace_all(text, |found: &Captures| {
            let at: DateTime<Utc> = found[0].parse().unwrap();
            self.time(at.timestamp_millis())
                .unwrap_or_else(|| found[0].to_owned())
        });
        let (fixture, new) = (self.fixture, &mut self.new);
        let named = self.id.replace_all(&named, |found: &Captures| {
            if fixture.contains(&found[0]) {
                return found[0].to_owned();
            }
            let next = new.len() + 1;
            let number = new.entry(found[0].parse().unwrap()).or_insert(next);
            format!("<id {number}>")
        });
        named.into_owned()
    }
    fn replace(&mut self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.text(text),
            Value::Number(number) => {
                // A number stays apart from a text with the same time.
                if let Some(name) = number.as_i64().and_then(|at| self.time(at)) {
                    *value = json!({"milliseconds":name});
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.replace(item)),
            Value::Object(fields) => fields.values_mut().for_each(|item| self.replace(item)),
            _ => {}
        }
    }
}

/// A change: who sends it, its method, path, `Idempotency-Key` and body.
pub type Write = (Way, Method, &'static str, Option<&'static str>, Value);

pub struct Answers<'a> {
    client: &'a Client,
    people: &'a [&'a Person<'a>],
    names: Names,
    /// What this feature changes in a body first, such as the order of a list that has
    /// none.
    prepare: fn(&mut Value),
    found: Vec<Value>,
}
impl<'a> Answers<'a> {
    pub fn new(
        client: &'a Client,
        people: &'a [&'a Person<'a>],
        newest: DateTime<Utc>,
        fixture: &'static str,
        prepare: fn(&mut Value),
    ) -> Self {
        Self {
            client,
            people,
            names: Names::new(newest, fixture),
            prepare,
            found: vec![],
        }
    }

    fn url(way: Way, path: &str) -> String {
        match way {
            Way::Web => format!("/api/{path}"),
            Way::App => format!("/api/v1/{path}"),
        }
    }

    /// Ask as everybody. `fill` puts what only a run knows, such as a time, into a path.
    pub async fn reads(&mut self, reads: &[(Way, &str)], fill: impl Fn(&str) -> String) {
        for &(way, path) in reads {
            let url = Self::url(way, path);
            // Without a sign-in only the route matters.
            if !path.contains('?') {
                let request = self.client.get(format!("{URL}{url}"));
                self.add(format!("nobody GET {url}"), request).await;
            }
            for person in self.people {
                let request = person.get(way, &fill(path));
                self.add(format!("{} GET {url}", person.id), request).await;
            }
        }
    }

    /// Everybody sends each change, before the next one.
    pub async fn writes(&mut self, writes: &[Write]) {
        for (way, method, path, key, sent) in writes {
            let url = Self::url(*way, path);
            for person in self.people {
                // `send` adds a key of its own, and this needs these or none.
                let request = person.send(*way, method.clone(), path, sent.clone());
                let mut request = request.build().unwrap();
                request.headers_mut().remove("idempotency-key");
                if let Some(key) = key {
                    let key = key.parse().unwrap();
                    request.headers_mut().insert("idempotency-key", key);
                }
                let request = RequestBuilder::from_parts(self.client.clone(), request);
                let key = key.map_or("no key".into(), |key| format!("key {}", &key[35..]));
                let name = format!("{} {method} {url} {sent} ({key})", person.id);
                self.add(name, request).await;
            }
        }
    }

    /// One more answer, for a request that the lists cannot describe.
    pub async fn add(&mut self, name: String, request: RequestBuilder) {
        self.store(name, request.send().await.unwrap()).await;
    }

    /// The same for an answer that is there already.
    async fn store(&mut self, name: String, response: Response) {
        let status = response.status().as_u16();
        let mut headers = BTreeMap::new();
        for (name, value) in response.headers() {
            headers.insert(name.as_str().to_owned(), value.to_str().unwrap().to_owned());
        }
        for unimportant in ["date", "content-length"] {
            headers.remove(unimportant);
        }
        for (name, value) in EVERYWHERE {
            let found = headers.remove(name).expect(name);
            if found != value {
                headers.insert(name.into(), found);
            }
        }
        if let Some(timing) = headers.get_mut("server-timing") {
            *timing = timing.trim_end_matches(|c: char| !c.is_alphabetic()).into();
        }
        let text = response.text().await.unwrap();
        assert!(!text.contains(SECRET), "{name}");
        let mut body = serde_json::from_str(&text).unwrap_or(json!(text));
        (self.prepare)(&mut body);
        self.names.replace(&mut body);
        self.found
            .push(json!({"request":name,"status":status,"headers":headers,"body":body}));
    }

    /// What a server behind `trap` asked, and how often. `trap` stands in for the public
    /// services too, and there the path begins with the name of the service.
    pub fn outside(&mut self, asked: &Mutex<Vec<String>>) {
        let mut lines = BTreeMap::<_, usize>::new();
        for line in asked.lock().unwrap().iter() {
            let store = line.starts_with("CONNECT storage.example.test:443 ");
            assert!(store || line.contains(" /"), "{line}");
            *lines.entry(line.replacen(" /", " ", 1)).or_default() += 1;
        }
        self.found
            .push(json!({"request":"what left the server","asked":lines}));
    }

    /// Compare with what is stored in `NAME_answers.json`.
    pub fn compare(self, name: &str, stored: &str) {
        let found = format!("{}\n", serde_json::to_string_pretty(&self.found).unwrap());
        if found != stored {
            let file = format!("{}/{name}_answers.json", env!("CARGO_TARGET_TMPDIR"));
            std::fs::write(&file, &found).unwrap();
            panic!(
                "{name} answers differently. Compare {file} with {name}_answers.json.\n{}",
                kamille_platform::stored::difference(stored, &found)
            );
        }
    }
}

/// A signed address without what depends on the time that it was signed at. An address for a
/// whole day changes at midnight too. The path and the other fields stay, such as how long it
/// is valid. Any other text stays as it is.
pub fn signed_address(text: &str) -> String {
    let Some((path, query)) = text
        .split_once('?')
        .filter(|(_, query)| query.contains("X-Amz-Signature="))
    else {
        return text.to_owned();
    };
    let fields = query.split('&').map(|field| match field.split_once('=') {
        Some((name @ ("X-Amz-Credential" | "X-Amz-Date" | "X-Amz-Signature"), _)) => {
            format!("{name}=<signed>")
        }
        _ => field.to_owned(),
    });
    format!("{path}?{}", fields.collect::<Vec<_>>().join("&"))
}

#[test]
fn a_signed_address_is_the_same_on_every_day() {
    let signed = |day: &str, seconds: u32, signature: &str| {
        signed_address(&format!(
            "https://files.test/a.jpg?response-content-type=image%2Fjpeg&X-Amz-Credential=key%2F{day}%2Fauto&X-Amz-Date={day}T000000Z&X-Amz-Expires={seconds}&X-Amz-Signature={signature}"
        ))
    };
    let first = signed("20270101", 60, "ab12");
    assert_eq!(
        first,
        "https://files.test/a.jpg?response-content-type=image%2Fjpeg&X-Amz-Credential=<signed>&X-Amz-Date=<signed>&X-Amz-Expires=60&X-Amz-Signature=<signed>"
    );
    assert_eq!(first, signed("20270102", 60, "cd34"));
    assert_ne!(first, signed("20270101", 61, "ab12"));
    for other in ["What is X-Amz-Signature=1", "/api/files/1?size=small"] {
        assert_eq!(signed_address(other), other);
    }
}

#[test]
fn what_differs_from_run_to_run_gets_a_name() {
    let (kept, one, two) = (
        "10000000-0000-4000-8000-000000000001",
        "20000000-0000-4000-8000-000000000002",
        "30000000-0000-4000-8000-000000000003",
    );
    let newest = "2027-01-01T12:00:00.000Z";
    let mut names = Names::new(newest.parse().unwrap(), kept);
    let mut body = json!({
        "ids": [kept, two, one, format!("book:{two}:finished")],
        "at": [newest, "2027-01-01T11:59:00.000Z", "2027-01-01T11:59:00.001Z"],
        "milliseconds": 1_798_804_800_000_i64,
        "count": 2,
    });
    names.replace(&mut body);
    assert_eq!(
        body,
        json!({
            "ids": [kept, "<id 1>", "<id 2>", "book:<id 1>:finished"],
            "at": ["<newest +0 min>", "<newest -1 min>", "2027-01-01T11:59:00.001Z"],
            "milliseconds": {"milliseconds": "<newest +0 min>"},
            "count": 2,
        })
    );
    // The same id keeps its name in later answers.
    assert_eq!(names.text(one), "<id 2>");
}
