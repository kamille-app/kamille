//! Imports of books from Goodreads and StoryGraph and of films from Letterboxd, on the website
//! and in the app. Beside each answer is every row that the request changed, and what it asked
//! the storage. `jobs/` has what becomes of an import in the queue; here it waits forever, see
//! `imports_test.hold()`.
use super::{Answers, Setup, signed_address};
use crate::{
    ORIGIN, URL, client, database,
    direct_sharing::{Person, Way},
    start_with,
};
use axum::{
    Router,
    body::Bytes,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, NaiveDateTime, SecondsFormat, TimeDelta, Utc};
use regex::{Captures, Regex};
use reqwest::{Method, RequestBuilder};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, HashMap},
    io::Write,
    sync::{Arc, LazyLock, Mutex, OnceLock},
};
use tokio::sync::Notify;

/// With the ids that the fixture puts together from a number.
static FIXTURE: LazyLock<String> = LazyLock::new(|| {
    let ids = (1..=99).flat_map(|n| [id(true, n), id(false, n)]);
    let keys = (1..=99).map(key);
    let all: Vec<_> = ids.chain(keys).chain([NONE.into()]).collect();
    include_str!("imports_answers.sql").to_owned() + &all.join(" ")
});
const GOODREADS: &str = include_str!("../../src/public/media/imports/fixtures/goodreads.csv");
const STORYGRAPH: &str = include_str!("../../src/public/media/imports/fixtures/storygraph.csv");
const DIARY: &str = include_str!("../../src/public/media/imports/fixtures/letterboxd-diary.csv");
const WATCHLIST: &str =
    include_str!("../../src/public/media/imports/fixtures/letterboxd-watchlist.csv");

/// When this test began. What is newer has the time of a request.
static BEGAN: OnceLock<DateTime<Utc>> = OnceLock::new();

/// An id that nothing has.
const NONE: &str = "00000000-0000-0000-0000-000000000000";
fn id(books: bool, n: u8) -> String {
    format!(
        "c8{}00000-0000-4000-8000-{n:012}",
        if books { 1 } else { 2 }
    )
}
fn key(n: u8) -> String {
    format!("c8a00000-0000-4000-8000-{n:012}")
}
/// Where the imports of this kind are.
fn base(way: Way, books: bool) -> &'static str {
    match (way, books) {
        (Way::Web, true) => "reading/imports",
        (Way::App, true) => "books/imports",
        (_, false) => "watching/imports",
    }
}
fn letterboxd(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, text) in files {
        // How well a file is packed can change with the library.
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file(*name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
fn library(books: bool) -> Vec<u8> {
    if books {
        return GOODREADS.into();
    }
    letterboxd(&[
        ("diary.csv", DIARY),
        ("watchlist.csv", WATCHLIST),
        ("lists/quiet.csv", "not read"),
    ])
}

/// The storage, and the proxy for every other request of the server.
#[derive(Default)]
struct Storage {
    files: Mutex<HashMap<String, Bytes>>,
    asked: Mutex<Vec<String>>,
    /// It answers each request for a file with this.
    fails: Mutex<Option<StatusCode>>,
    /// The next answer waits for the second of these. The first says that it was asked.
    slow: Mutex<Option<Arc<(Notify, Notify)>>>,
}
/// Where a server of the Compose file keeps its files. It asks them over HTTP, so through the
/// proxy, and its answers have the address of the website.
const HOST: &str = "http://storage:9000";
const SETTINGS: [(&str, &str); 3] = [
    ("S3_ENDPOINT", HOST),
    ("S3_BUCKET", "kamille-uploads"),
    ("KAMILLE_STORAGE_PROXY", "1"),
];

async fn storage(State(storage): State<Arc<Storage>>, request: Request) -> Response {
    let (method, address) = (request.method().clone(), request.uri().to_string());
    let Some(path) = address.strip_prefix(HOST) else {
        storage
            .asked
            .lock()
            .unwrap()
            .push(format!("{method} {address}"));
        return StatusCode::NOT_FOUND.into_response();
    };
    let (path, query) = path.split_once('?').unwrap();
    // The jobs of the server erase files of other fixtures.
    if !path.contains("/users/import-") {
        return StatusCode::NO_CONTENT.into_response();
    }
    assert!(query.contains("X-Amz-Signature="));
    storage
        .asked
        .lock()
        .unwrap()
        .push(format!("{method} {path}"));
    let slow = storage.slow.lock().unwrap().take();
    if let Some(wait) = slow {
        wait.0.notify_one();
        wait.1.notified().await;
    }
    if let Some(status) = *storage.fails.lock().unwrap() {
        return status.into_response();
    }
    let mut files = storage.files.lock().unwrap();
    match method.as_str() {
        "GET" => match files.get(path) {
            Some(file) => file.clone().into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "DELETE" => {
            files.remove(path);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

/// A text without what is new in each run: times of requests, the day in the name of a file
/// and what a signature makes of them.
fn steady(text: &str) -> String {
    static TIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d+)?(Z|\+00:00)?$").unwrap()
    });
    static DAY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"-import/20[2-9]\d/\d\d/\d\d/").unwrap());
    static WAIT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"Try again in (\d+) seconds").unwrap());
    if TIME.is_match(text) {
        let bare = text.trim_end_matches('Z').trim_end_matches("+00:00");
        let at = bare.parse::<NaiveDateTime>().unwrap().and_utc();
        // Half of a minute is enough for a request, and no fixture has a later time.
        for (minutes, name) in [
            (0, "<now>"),
            (10, "<in 10 min>"),
            (15, "<in 15 min>"),
            (50, "<in 50 min>"),
        ] {
            let asked = at - TimeDelta::minutes(minutes);
            if asked >= *BEGAN.get().unwrap() && asked <= Utc::now() {
                return name.into();
            }
        }
        return at.to_rfc3339_opts(SecondsFormat::Millis, true);
    }
    let text = signed_address(text)
        .replace(
            &format!("{HOST}/kamille-uploads/"),
            "https://storage.example.test/images/",
        )
        .replace(
            &format!("{ORIGIN}/kamille-uploads/"),
            "https://storage.example.test/images/",
        )
        .replace("kamille-uploads", "images");
    let text = DAY.replace_all(&text, "-import/<day>/");
    WAIT.replace_all(&text, |found: &Captures| {
        wait(&found[1]);
        "Try again in <49 min>"
    })
    .into_owned()
}
/// The oldest of too many uploads was 10 minutes before this test began.
fn wait(seconds: &str) {
    let seconds: i64 = seconds.parse().unwrap();
    let since = (Utc::now() - *BEGAN.get().unwrap()).num_seconds();
    assert!((3000 - since - 1..=3000).contains(&seconds), "{seconds}");
}
fn each(value: &mut Value) {
    match value {
        Value::String(text) => *text = steady(text),
        Value::Array(items) => {
            items.iter_mut().for_each(each);
            // Only a long list to take pages from has so many.
            if items.len() > 20 {
                let (first, last) = (items[0].clone(), items.pop().unwrap());
                *value = json!({"items":items.len()+1,"first":first,"last":last});
            }
        }
        Value::Object(fields) => fields.values_mut().for_each(each),
        _ => {}
    }
}

/// The name of each row, and whose it is.
type Rows = Vec<([String; 2], Map<String, Value>)>;

struct Run<'a> {
    answers: Answers<'a>,
    auth: &'a PgPool,
    storage: Arc<Storage>,
    rows: Rows,
}
impl Run<'_> {
    async fn sql(&self, call: &str) -> Value {
        sqlx::query_scalar::<_, Option<Value>>(&format!("SELECT to_jsonb(imports_test.{call})"))
            .fetch_one(self.auth)
            .await
            .unwrap()
            .unwrap_or_default()
    }

    async fn now(&self) -> Rows {
        let rows = self.sql("rows()").await;
        let rows = rows.as_array().unwrap().iter().map(|row| {
            let id = format!("{} {}", row["table"].as_str().unwrap(), row["id"]);
            let who = row["who"].as_str().unwrap().to_owned();
            let row = row["row"].as_object().unwrap().clone();
            ([id.replace('"', ""), who], row)
        });
        rows.collect()
    }
    /// After a change by this test itself.
    async fn look(&mut self) {
        self.rows = self.now().await;
    }

    /// What is new, gone or other than before, a line for each row.
    async fn changes(&mut self) -> Vec<Value> {
        let now = self.now().await;
        let before: BTreeMap<_, _> = self.rows.iter().cloned().collect();
        let after: BTreeMap<_, _> = now.iter().cloned().collect();
        let mut lines = vec![];
        for (id, _) in &self.rows {
            if !after.contains_key(id) {
                lines.push((format!("- {}", id.join(" of ")), None));
            }
        }
        for (id, row) in &now {
            let Some(old) = before.get(id) else {
                lines.push((format!("+ {}", id[0]), Some(row.clone())));
                continue;
            };
            let gone = old.keys().filter(|name| !row.contains_key(*name));
            let mut other: Map<_, _> = gone.map(|name| (name.clone(), Value::Null)).collect();
            let changed = row
                .iter()
                .filter(|(name, value)| old.get(*name) != Some(value));
            other.extend(changed.map(|(name, value)| (name.clone(), value.clone())));
            if !other.is_empty() {
                lines.push((format!("~ {}", id[0]), Some(other)));
            }
        }
        self.rows = now;
        let lines = lines.into_iter().map(|(name, row)| {
            let mut row = Value::from(row);
            each(&mut row);
            self.answers.names.replace(&mut row);
            let name = self.answers.names.text(&name).replace('"', "");
            json!(if row.is_null() {
                name
            } else {
                format!("{name} {row}")
            })
        });
        lines.collect()
    }

    /// Store the answer with what the request did.
    async fn add(&mut self, name: &str, request: RequestBuilder) {
        let name = self.answers.names.text(name);
        self.answers.add(name, request).await;
        self.did().await;
    }
    async fn did(&mut self) {
        let changed = self.changes().await;
        let asked = std::mem::take(&mut *self.storage.asked.lock().unwrap());
        let asked: Vec<_> = asked
            .iter()
            .map(|line| json!(self.answers.names.text(&steady(line))))
            .collect();
        let answer = self.answers.found.last_mut().unwrap();
        for (name, lines) in [("changed", changed), ("storage", asked)] {
            if !lines.is_empty() {
                answer[name] = lines.into();
            }
        }
        if answer["status"] == 429
            && let Some(seconds) = answer["headers"].get_mut("retry-after")
        {
            wait(seconds.as_str().unwrap());
            *seconds = json!("<49 min>");
        }
    }

    async fn get(&mut self, person: &Person<'_>, way: Way, path: &str) {
        let name = format!("{} GET {}", person.id, Answers::url(way, path));
        self.add(&name, person.get(way, path)).await;
    }

    /// A change. Without a number the key is a new one, which the website does not have.
    async fn send(&mut self, person: &Person<'_>, what: What<'_>, sent: Value) {
        let What(way, method, path, number) = what;
        let mut request = person
            .send(way, method.clone(), path, sent.clone())
            .build()
            .unwrap();
        if let Some(number) = number {
            let headers = request.headers_mut();
            headers.insert("idempotency-key", key(number).parse().unwrap());
        }
        let request = RequestBuilder::from_parts(person.client.clone(), request);
        let sent = if sent.is_null() {
            String::new()
        } else {
            format!(" {sent}")
        };
        let with = number.map_or(String::new(), |n| format!(" (key {n})"));
        let url = Answers::url(way, path);
        self.add(
            &format!("{} {method} {url}{sent}{with}", person.id),
            request,
        )
        .await;
    }

    /// Reserve an upload, and give its id and where its file goes.
    async fn reserve(
        &mut self,
        person: &Person<'_>,
        way: Way,
        books: bool,
        size: usize,
    ) -> (String, String) {
        let base = base(way, books);
        let path = format!(
            "{base}/{}",
            if way == Way::Web { "upload" } else { "uploads" }
        );
        self.send(
            person,
            What(way, Method::POST, &path, None),
            json!({"sizeBytes":size}),
        )
        .await;
        let upload = self.sql(&format!("upload('{}')", person.id)).await;
        let text = |name: &str| upload[name].as_str().unwrap().to_owned();
        (text("id"), text("path"))
    }
    /// The same with a file that has arrived.
    async fn upload(&mut self, person: &Person<'_>, way: Way, books: bool, file: &[u8]) -> String {
        let (id, path) = self.reserve(person, way, books, file.len()).await;
        let file = Bytes::copy_from_slice(file);
        self.storage.files.lock().unwrap().insert(path, file);
        id
    }
    /// Start an import from an upload.
    async fn start(&mut self, person: &Person<'_>, way: Way, books: bool, upload: &str) {
        self.send(
            person,
            What(way, Method::POST, base(way, books), None),
            start(way, books, upload),
        )
        .await;
    }
    /// Without any import, and without a word about it.
    async fn clear(&mut self, person: &Person<'_>) {
        self.sql(&format!("clear('{}')", person.id)).await;
        self.look().await;
    }
    async fn note(&mut self, text: &str) {
        self.answers.found.push(json!({"meanwhile":text}));
        self.look().await;
    }
    async fn happened(&mut self, upload: &str, what: &str) {
        self.sql(&format!("happened('{upload}','{what}')")).await;
        self.note(&format!("the file is {what}")).await;
    }

    /// Only this import, in this state for so many minutes.
    async fn only(&mut self, person: &Person<'_>, books: bool, n: u8, state: &str, age: i32) {
        self.sql(&format!("clear('{}')", person.id)).await;
        self.also(person, books, n, state, age).await;
    }
    async fn also(&mut self, person: &Person<'_>, books: bool, n: u8, state: &str, age: i32) {
        let kind = if books { "books" } else { "films" };
        self.sql(&format!("{kind}('{}',{n},'{state}',{age})", person.id))
            .await;
        self.note(&format!("{} has {kind} {n}: {state}, {age} min", person.id))
            .await;
    }
}
struct What<'a>(Way, Method, &'a str, Option<u8>);

fn start(way: Way, books: bool, upload: &str) -> Value {
    match (way, books) {
        (Way::Web, true) => json!({"uploadId":upload,"isQueued":true}),
        (Way::Web, false) => json!({"uploadId":upload,"fileName":"C:\\files\\my films.zip"}),
        (Way::App, _) => json!({"uploadId":upload}),
    }
}

const BOOKS: [&str; 14] = [
    "matching",
    "matching, second batch",
    "matching, second try",
    "ready",
    "ready, StoryGraph",
    "ready, no books",
    "running",
    "running, second batch",
    "running, one failed",
    "done",
    "done, one failed",
    "failed",
    "failed, nothing known",
    "failed, other words",
];
const FILMS: [&str; 11] = [
    "matching",
    "matching, no film yet",
    "ready",
    "ready, many films",
    "ready, no films",
    "running",
    "done",
    "done, one failed",
    "failed",
    "failed, nothing known",
    "failed, other words",
];

/// The pages of the rows of a ready import.
const ROWS: &[&str] = &[
    "state=new",
    "state=already_added",
    "state=needs_choice",
    "state=left_out",
    "state=unreadable",
    "limit=2",
    // After the rows 3 and 1.
    "limit=2&cursor=WyJpbXBvcnQtcm93cyIsIjMiXQ",
    "cursor=WyJpbXBvcnQtcm93cyIsIjEiXQ&state=new&limit=100",
    "limit=0",
    "limit=101",
    "limit=two&cursor=two&state=two",
];
const VIEWS: &[&str] = &[
    "view=films",
    "view=films&section=needs",
    "view=films&section=matched",
    "view=films&section=other&offset=1",
    "view=films&offset=",
    "view=films&section=needs&after=1",
    "view=films&section=needs&after=",
    "view=films&section=needs&after=9",
    "view=films&offset=one",
    "view=films&offset=-1",
    "view=films&after=4294967296",
    "view=films&section=%00",
    "view=other",
];

/// Everything that shows an import.
async fn show(run: &mut Run<'_>, person: &Person<'_>, books: bool, n: u8) {
    let id = id(books, n);
    let (web, app) = (base(Way::Web, books), base(Way::App, books));
    run.get(person, Way::Web, web).await;
    run.get(person, Way::Web, &format!("{web}/{id}")).await;
    if !books {
        run.get(person, Way::Web, &format!("{web}/{id}?view=films"))
            .await;
    }
    run.get(person, Way::App, &format!("{app}/current")).await;
    run.get(person, Way::App, &format!("{app}/{id}")).await;
    run.get(person, Way::App, &format!("{app}/{id}/rows")).await;
}

/// Each state as the website and the app show it, and the addresses of pages.
async fn look_at_all(run: &mut Run<'_>, reader: &Person<'_>, friend: &Person<'_>) {
    for books in [true, false] {
        let states: &[&str] = if books { &BOOKS } else { &FILMS };
        for (n, state) in (1..).zip(states) {
            run.only(reader, books, n, state, 2).await;
            show(run, reader, books, n).await;
            if *state == "ready" {
                let (web, app) = (base(Way::Web, books), base(Way::App, books));
                let id = id(books, n);
                for query in ROWS {
                    run.get(reader, Way::App, &format!("{app}/{id}/rows?{query}"))
                        .await;
                }
                // Books have only one view.
                for query in if books { &VIEWS[..1] } else { VIEWS } {
                    run.get(reader, Way::Web, &format!("{web}/{id}?{query}"))
                        .await;
                }
                let upper = id.to_uppercase();
                run.get(reader, Way::Web, &format!("{web}/{upper}")).await;
                run.get(reader, Way::App, &format!("{app}/{upper}")).await;
                show(run, friend, books, n).await;
            }
            if *state == "ready, many films" {
                let id = id(books, n);
                for query in [
                    "offset=50",
                    "section=needs&after=102",
                    "section=matched&after=50",
                ] {
                    let path = format!("watching/imports/{id}?view=films&{query}");
                    run.get(reader, Way::Web, &path).await;
                }
                let path = format!("watching/imports/{id}/rows?limit=100");
                run.get(reader, Way::App, &path).await;
            }
        }
        run.only(reader, books, 90, "failed", 5).await;
        // Of two with one moment the list takes the later id. A later one comes before both.
        run.also(reader, books, 91, "failed, nothing known", 5)
            .await;
        show(run, reader, books, 90).await;
        run.also(reader, books, 92, "done", 1).await;
        run.also(
            reader,
            books,
            93,
            if books {
                "ready, StoryGraph"
            } else {
                "ready, no films"
            },
            3,
        )
        .await;
        run.get(reader, Way::Web, base(Way::Web, books)).await;
        run.get(
            reader,
            Way::App,
            &format!("{}/current", base(Way::App, books)),
        )
        .await;
        for path in ["one", NONE] {
            run.get(
                reader,
                Way::Web,
                &format!("{}/{path}", base(Way::Web, books)),
            )
            .await;
            for rest in ["", "/rows"] {
                run.get(
                    reader,
                    Way::App,
                    &format!("{}/{path}{rest}", base(Way::App, books)),
                )
                .await;
            }
        }
        run.clear(reader).await;
    }
    run.get(reader, Way::Web, "watching/imports/one?view=films")
        .await;
    run.look().await;
}

/// An import that stood still for more than 30 minutes ends with the first look at it. Every
/// address finds one that nobody saw.
async fn stand_still(run: &mut Run<'_>, reader: &Person<'_>, friend: &Person<'_>) {
    for books in [true, false] {
        let (web, app) = (base(Way::Web, books), base(Way::App, books));
        let id = id(books, 40);
        let states = if books {
            ["matching", "running, second batch", "running, one failed"]
        } else {
            ["matching", "matching, no film yet", "running"]
        };
        for (turn, (way, path)) in [
            (Way::Web, web.to_owned()),
            (Way::Web, format!("{web}/{id}")),
            (Way::Web, format!("{web}/{id}?view=films")),
            (Way::App, format!("{app}/current")),
            (Way::App, format!("{app}/{id}")),
            (Way::App, format!("{app}/{id}/rows")),
        ]
        .into_iter()
        .enumerate()
        {
            if books && turn == 2 {
                continue;
            }
            run.only(reader, books, 40, states[turn % 3], 31).await;
            run.get(reader, way, &path).await;
        }
        // Not yet.
        run.only(reader, books, 40, states[0], 25).await;
        run.get(reader, Way::App, &format!("{app}/{id}")).await;
        // This one wants no notice.
        run.only(friend, books, 41, states[1], 40).await;
        let other = self::id(books, 41);
        run.get(friend, Way::Web, &format!("{web}/{other}")).await;
        // One of somebody else. Only for books a server looks after it, and not for its owner.
        run.only(friend, books, 41, states[1], 40).await;
        run.only(reader, books, 42, "ready", 2).await;
        show(run, reader, books, 42).await;
        // A review that nobody finished for a day.
        for (way, path) in [
            (Way::Web, web.to_owned()),
            (Way::App, format!("{app}/{}", self::id(books, 43))),
        ] {
            run.only(reader, books, 43, "ready", 25 * 60).await;
            run.get(reader, way, &path).await;
        }
        for person in [reader, friend] {
            run.clear(person).await;
        }
        run.look().await;
    }
}

/// From the upload to an import: what a file can be, and what can happen to it.
async fn files(run: &mut Run<'_>, person: &Person<'_>, way: Way, books: bool) {
    let good = library(books);
    let place = base(way, books);
    let path = format!(
        "{place}/{}",
        if way == Way::Web { "upload" } else { "uploads" }
    );
    for size in [
        json!(0),
        json!("9"),
        json!(1.5),
        json!(10 * 1024 * 1024 + 1),
        Value::Null,
    ] {
        run.send(
            person,
            What(way, Method::POST, &path, None),
            json!({"sizeBytes":size}),
        )
        .await;
    }
    // The file did not arrive.
    let (upload, at) = run.reserve(person, way, books, good.len()).await;
    run.start(person, way, books, &upload).await;
    run.start(person, way, books, &upload).await;
    if way == Way::App {
        // The phone may send it now, and ask again.
        let file = Bytes::copy_from_slice(&good);
        run.storage.files.lock().unwrap().insert(at, file);
    }
    let first = match way {
        Way::App => upload,
        Way::Web => run.upload(person, way, books, &good).await,
    };
    run.start(person, way, books, &first).await;
    run.start(person, way, books, &first).await;
    let made = run.sql("rows()").await;
    let made = made.as_array().unwrap().iter().find(|row| {
        row["table"] == if books { "books" } else { "films" } && row["row"]["user_id"] == person.id
    });
    let made = made.unwrap()["id"].as_str().unwrap().to_owned();
    run.get(person, way, &format!("{place}/{made}")).await;
    if way == Way::App {
        run.get(person, way, &format!("{place}/{made}/rows")).await;
    }
    // Another one while this one waits, and after it is gone.
    let second = run.upload(person, way, books, &good).await;
    run.start(person, way, books, &second).await;
    run.send(
        person,
        What(way, Method::DELETE, &format!("{place}/{made}"), None),
        Value::Null,
    )
    .await;
    run.get(person, way, &format!("{place}/{made}")).await;
    run.start(person, way, books, &second).await;

    // A review that is open makes place for a new one.
    run.only(person, books, 50, "ready", 2).await;
    run.also(person, books, 51, "failed", 3).await;
    run.also(person, books, 52, "done", 4).await;
    let other = if books {
        STORYGRAPH.into()
    } else {
        letterboxd(&[("letterboxd-me/watchlist.csv", WATCHLIST)])
    };
    let third = run.upload(person, way, books, &other).await;
    run.start(person, way, books, &third).await;
    run.clear(person).await;

    // Files that are no library, or not the one that was announced.
    for (said, file) in [
        (good.len() + 1, &good[..]),
        (good.len() - 1, &good[..]),
        (good.len(), b"Date,Name\n1,2"),
        (13, b"Date,Name\n1,2"),
        (4, b"PK\x05\x06"),
    ] {
        let (upload, at) = run.reserve(person, way, books, said).await;
        let file = Bytes::copy_from_slice(file);
        run.storage.files.lock().unwrap().insert(at, file);
        run.start(person, way, books, &upload).await;
    }
    run.start(person, way, books, &third).await;

    for what in [
        "reserved 51 minutes ago",
        "read by another server",
        "given up",
    ] {
        let upload = run.upload(person, way, books, &good).await;
        run.happened(&upload, what).await;
        run.start(person, way, books, &upload).await;
        if what == "read by another server" {
            run.happened(&upload, "read by a server that stopped").await;
            // The storage does not work, and then it does.
            for fails in [Some(StatusCode::BAD_GATEWAY), None] {
                *run.storage.fails.lock().unwrap() = fails;
                run.start(person, way, books, &upload).await;
            }
            run.clear(person).await;
        }
    }
    // A server reads one file at a time.
    let upload = run.upload(person, way, books, &good).await;
    let wait = Arc::new((Notify::new(), Notify::new()));
    *run.storage.slow.lock().unwrap() = Some(wait.clone());
    let request = person.send(way, Method::POST, place, start(way, books, &upload));
    let reading = tokio::spawn(request.send());
    wait.0.notified().await;
    let asked = std::mem::take(&mut *run.storage.asked.lock().unwrap());
    run.look().await;
    run.start(person, way, books, &upload).await;
    wait.1.notify_one();
    let response = reading.await.unwrap().unwrap();
    run.storage.asked.lock().unwrap().splice(0..0, asked);
    let name = format!("{} POST {} beside it", person.id, Answers::url(way, place));
    run.answers.store(name, response).await;
    run.did().await;
    run.clear(person).await;

    // An upload of the other kind, of somebody else or of nobody.
    let wrong = run.upload(person, way, !books, &library(!books)).await;
    for upload in [&wrong[..], NONE, "one"] {
        run.start(person, way, books, upload).await;
    }
    run.send(person, What(way, Method::POST, place, None), json!({}))
        .await;
}

/// The answer to a request that only the website or only the app can send.
async fn odd_requests(run: &mut Run<'_>, web: &Person<'_>, app: &Person<'_>) {
    let id = NONE;
    for books in [true, false] {
        // A page from before the last change of the website sends the file itself, or for books
        // does not know of the queue.
        let path = base(Way::Web, books);
        let request = web.send(Way::Web, Method::POST, path, Value::Null);
        let request = request
            .header("content-type", "multipart/form-data; boundary=x")
            .body("--x--");
        run.add(&format!("{} POST /api/{path} with a form", web.id), request)
            .await;
        let request = web.send(Way::Web, Method::POST, path, Value::Null);
        let request = request.header("content-type", "application/json").body("{");
        run.add(
            &format!("{} POST /api/{path} with half an object", web.id),
            request,
        )
        .await;
        let app_path = base(Way::App, books);
        let request = app.send(Way::App, Method::POST, app_path, json!({"uploadId":id}));
        let mut request = request.build().unwrap();
        request.headers_mut().remove("idempotency-key");
        let request = RequestBuilder::from_parts(app.client.clone(), request);
        run.add(
            &format!("{} POST /api/v1/{app_path} without a key", app.id),
            request,
        )
        .await;
    }
    for sent in [
        json!({"uploadId":id}),
        json!({"uploadId":id,"isQueued":false}),
        json!({"uploadId":id,"isQueued":1}),
    ] {
        run.send(
            web,
            What(Way::Web, Method::POST, "reading/imports", None),
            sent,
        )
        .await;
    }
    for name in [json!(7), json!("x".repeat(1025))] {
        let long = name.as_str().is_some();
        let request = web.send(
            Way::Web,
            Method::POST,
            "watching/imports",
            json!({"uploadId":id,"fileName":name}),
        );
        let name = if long { "1025 letters" } else { "7" };
        run.add(
            &format!("{} POST /api/watching/imports with the name {name}", web.id),
            request,
        )
        .await;
    }
}

/// Every choice for a row, on the website.
async fn choose_on_the_web(run: &mut Run<'_>, books: &Person<'_>, films: &Person<'_>) {
    let choose = |ready: bool| {
        let n = if ready { 60 } else { 61 };
        format!("reading/imports/{}/match", id(true, n))
    };
    run.only(books, true, 60, "ready", 2).await;
    for (row, book) in [
        // In the catalogue, on the shelf, chosen for another row, and unknown.
        (json!(4), json!(890001)),
        (json!(4), json!(890002)),
        (json!(4), json!(890098)),
        (json!(2), json!(890098)),
        (json!(5), json!(890001)),
        (json!(99), json!(890001)),
        (json!(0), json!(890001)),
        (json!("4"), json!(890001)),
        (json!(4), json!(2_147_483_648_i64)),
        (json!(4), Value::Null),
    ] {
        let sent = json!({"rowNumber":row,"hardcoverBookId":book});
        run.send(
            books,
            What(Way::Web, Method::POST, &choose(true), None),
            sent,
        )
        .await;
    }
    let sent = json!({"rowNumber":2,"hardcoverBookId":890001});
    for state in ["matching", "running", "done", "failed"] {
        run.only(books, true, 61, state, 2).await;
        run.send(
            books,
            What(Way::Web, Method::POST, &choose(false), None),
            sent.clone(),
        )
        .await;
    }
    run.send(
        books,
        What(Way::Web, Method::POST, &choose(true), None),
        sent.clone(),
    )
    .await;
    run.send(
        books,
        What(Way::Web, Method::POST, "reading/imports/one/match", None),
        sent,
    )
    .await;

    run.only(films, false, 60, "ready", 2).await;
    let path = format!("watching/imports/{}/match", id(false, 60));
    let lantern = "The Lantern\u{1f}1931";
    let title = |n: u8| format!("c8c00000-0000-4000-8000-{n:012}");
    for sent in [
        json!({"key":lantern,"titleId":title(2)}),
        json!({"key":format!("  {lantern} "),"undo":true}),
        json!({"key":"Nowhere\u{1f}1999","titleId":title(1),"skip":false}),
        json!({"key":"Nowhere\u{1f}1999","skip":true,"undo":false}),
        json!({"key":"Nowhere\u{1f}1999","undo":true}),
        json!({"key":"Lantern\u{1f}","titleId":title(2).to_uppercase()}),
        json!({"key":"Left alone\u{1f}1950","undo":true}),
        json!({"key":lantern,"titleId":title(99)}),
        json!({"key":"Another\u{1f}","skip":true}),
        json!({"key":lantern}),
        json!({"key":lantern,"skip":true,"undo":true}),
        json!({"key":lantern,"skip":true,"titleId":title(1)}),
        json!({"key":lantern,"skip":"yes"}),
        json!({"key":lantern,"titleId":"one"}),
        json!({"key":lantern,"titleId":null}),
        json!({"key":"  ","skip":true}),
        json!({"key":"k".repeat(601),"skip":true}),
        json!({"skip":true}),
    ] {
        run.send(films, What(Way::Web, Method::POST, &path, None), sent)
            .await;
    }
    let path = format!("watching/imports/{}/match", id(false, 61));
    let sent = json!({"key":lantern,"skip":true});
    for state in ["matching", "running", "done", "failed"] {
        run.only(films, false, 61, state, 2).await;
        run.send(
            films,
            What(Way::Web, Method::POST, &path, None),
            sent.clone(),
        )
        .await;
    }
    let path = format!("watching/imports/{}/match", id(false, 62));
    run.send(
        films,
        What(Way::Web, Method::POST, &path, None),
        sent.clone(),
    )
    .await;
    run.send(
        films,
        What(Way::Web, Method::POST, "watching/imports/one/match", None),
        sent,
    )
    .await;
    run.clear(books).await;
    run.clear(films).await;
}

/// The same in the app, where a key belongs to one choice.
async fn choose_in_the_app(run: &mut Run<'_>, person: &Person<'_>, books: bool) {
    let place = base(Way::App, books);
    let rows = |n: u8, row: &str| format!("{place}/{}/rows/{row}", id(books, n));
    let title = |n: u8| format!("c8c00000-0000-4000-8000-{n:012}");
    run.only(person, books, 60, "ready", 2).await;
    let choices: Vec<(&str, Value)> = if books {
        vec![
            ("4", json!("890001")),
            ("4", json!("890002")),
            ("4", json!("890098")),
            ("2", Value::Null),
            ("2", json!("890003")),
            ("5", json!("890001")),
            ("99", json!("890001")),
            ("0", json!("890001")),
            ("04", json!("890001")),
            ("1000001", json!("890001")),
            ("4", json!("0890001")),
            ("4", json!("2147483648")),
            ("4", json!(890001)),
        ]
    } else {
        vec![
            ("0", json!(title(2))),
            ("0", Value::Null),
            ("3", json!(title(1).to_uppercase())),
            ("1", json!(title(3))),
            ("4", json!(title(1))),
            ("3", json!(title(99))),
            ("99", json!(title(1))),
            ("-1", json!(title(1))),
            ("00", json!(title(1))),
            ("0", json!("one")),
            ("0", json!(1)),
        ]
    };
    for (row, choice) in choices {
        let sent = json!({"matchId":choice});
        run.send(
            person,
            What(Way::App, Method::PATCH, &rows(60, row), None),
            sent,
        )
        .await;
    }
    run.send(
        person,
        What(Way::App, Method::PATCH, &rows(60, "3"), None),
        json!({}),
    )
    .await;
    let (row, one, other) = if books {
        ("4", json!("890001"), json!("890003"))
    } else {
        ("1", json!(title(1)), json!(title(2)))
    };
    for choice in [&one, &one, &other] {
        let sent = json!({"matchId":choice});
        run.send(
            person,
            What(Way::App, Method::PATCH, &rows(60, row), Some(1)),
            sent,
        )
        .await;
    }
    for state in ["matching", "running", "done", "failed"] {
        run.only(person, books, 61, state, 2).await;
        let sent = json!({"matchId":one});
        run.send(
            person,
            What(Way::App, Method::PATCH, &rows(61, row), None),
            sent,
        )
        .await;
    }
    let sent = json!({"matchId":one});
    run.send(
        person,
        What(Way::App, Method::PATCH, &rows(62, row), None),
        sent.clone(),
    )
    .await;
    let path = format!("{place}/one/rows/{row}");
    run.send(person, What(Way::App, Method::PATCH, &path, None), sent)
        .await;
    run.clear(person).await;
}

/// Confirm an import, twice, and take one away, in each state.
async fn confirm_and_remove(run: &mut Run<'_>, person: &Person<'_>, way: Way, books: bool) {
    let place = base(way, books);
    let word = if way == Way::Web { "confirm" } else { "start" };
    let states = ["matching", "ready", "running", "done", "failed"];
    for state in states {
        run.only(person, books, 70, state, 2).await;
        let path = format!("{place}/{}/{word}", id(books, 70));
        run.send(person, What(way, Method::POST, &path, None), Value::Null)
            .await;
        if state == "ready" {
            run.send(person, What(way, Method::POST, &path, None), Value::Null)
                .await;
            run.get(person, way, &format!("{place}/{}", id(books, 70)))
                .await;
        }
    }
    for missing in [id(books, 71), "one".into()] {
        let path = format!("{place}/{missing}/{word}");
        run.send(person, What(way, Method::POST, &path, None), Value::Null)
            .await;
        let path = format!("{place}/{missing}");
        run.send(person, What(way, Method::DELETE, &path, None), Value::Null)
            .await;
    }
    for state in states {
        run.only(person, books, 72, state, 2).await;
        let path = format!("{place}/{}", id(books, 72));
        run.send(person, What(way, Method::DELETE, &path, None), Value::Null)
            .await;
    }
    if way == Way::App {
        run.only(person, books, 73, "ready", 2).await;
        run.also(person, books, 74, "failed", 2).await;
        // The same key again, and for another import.
        for n in [73, 73, 74] {
            let path = format!("{place}/{}", id(books, n));
            run.send(
                person,
                What(way, Method::DELETE, &path, Some(2)),
                Value::Null,
            )
            .await;
        }
    }
    run.clear(person).await;
}

/// An upload and an import that the phone asks for twice, because it got no answer.
async fn repeats(run: &mut Run<'_>, person: &Person<'_>, books: bool) {
    let file = library(books);
    let (place, way) = (base(Way::App, books), Way::App);
    let path = format!("{place}/uploads");
    for size in [file.len(), file.len(), 7] {
        let sent = json!({"sizeBytes":size});
        run.send(person, What(way, Method::POST, &path, Some(3)), sent)
            .await;
    }
    let upload = run.sql(&format!("upload('{}')", person.id)).await;
    let at = upload["path"].as_str().unwrap().to_owned();
    run.storage.files.lock().unwrap().insert(at, file.into());
    let upload = upload["id"].as_str().unwrap();
    for id in [upload, upload, NONE] {
        let sent = json!({"uploadId":id});
        run.send(person, What(way, Method::POST, place, Some(4)), sent)
            .await;
    }
    // The address is for a file that the server has read by now.
    let sent = json!({"sizeBytes":library(books).len()});
    run.send(person, What(way, Method::POST, &path, Some(3)), sent)
        .await;
    run.clear(person).await;
}

/// Without Hardcover, or with one that does not let Kamille in, there are only films.
async fn without_hardcover(run: &mut Run<'_>, friend: &Person<'_>, again: &Person<'_>) {
    let size = json!({"sizeBytes":9});
    for person in [friend, again] {
        for (way, path) in [
            (Way::Web, "reading/imports/upload"),
            (Way::App, "books/imports/uploads"),
            (Way::Web, "watching/imports/upload"),
        ] {
            run.send(person, What(way, Method::POST, path, None), size.clone())
                .await;
        }
        run.only(person, true, 80, "ready", 2).await;
        for (way, word) in [(Way::Web, "confirm"), (Way::App, "start")] {
            let path = format!("{}/{}/{word}", base(way, true), id(true, 80));
            run.send(person, What(way, Method::POST, &path, None), Value::Null)
                .await;
        }
        show(run, person, true, 80).await;
        run.clear(person).await;
    }
    // It was there when the upload began.
    for way in [Way::Web, Way::App] {
        run.sql("hardcover('import-friend',true)").await;
        run.look().await;
        let upload = run.upload(friend, way, true, GOODREADS.as_bytes()).await;
        run.sql("hardcover('import-friend',false)").await;
        run.note("import-friend disconnects Hardcover").await;
        run.start(friend, way, true, &upload).await;
        run.clear(friend).await;
    }
}

async fn with_the_catalogue(run: &mut Run<'_>, friend: &Person<'_>) {
    for way in [Way::Web, Way::App] {
        let upload = run.upload(friend, way, true, GOODREADS.as_bytes()).await;
        run.start(friend, way, true, &upload).await;
        run.only(friend, true, 81, "ready", 2).await;
        let word = if way == Way::Web { "confirm" } else { "start" };
        let path = format!("{}/{}/{word}", base(way, true), id(true, 81));
        run.send(friend, What(way, Method::POST, &path, None), Value::Null)
            .await;
        run.clear(friend).await;
    }
}

async fn too_much(run: &mut Run<'_>, full: &Person<'_>, often: &Person<'_>) {
    for (person, size) in [(full, 11), (full, 10), (often, 10)] {
        for (way, path) in [
            (Way::Web, "reading/imports/upload"),
            (Way::App, "books/imports/uploads"),
            (Way::Web, "watching/imports/upload"),
            (Way::App, "watching/imports/uploads"),
        ] {
            let sent = json!({"sizeBytes":size});
            run.send(person, What(way, Method::POST, path, None), sent)
                .await;
        }
    }
}

/// Every change, for somebody else's import.
async fn of_somebody_else(run: &mut Run<'_>, reader: &Person<'_>, friend: &Person<'_>) {
    for books in [true, false] {
        run.only(reader, books, 85, "ready", 2).await;
        changes(run, friend, books, 85).await;
        run.clear(reader).await;
    }
    run.look().await;
}
async fn changes(run: &mut Run<'_>, person: &Person<'_>, books: bool, n: u8) {
    let id = id(books, n);
    let (web, app) = (base(Way::Web, books), base(Way::App, books));
    let (choice, row) = if books {
        (
            json!({"rowNumber":2,"hardcoverBookId":890001}),
            json!({"matchId":"890001"}),
        )
    } else {
        (
            json!({"key":"The Lantern\u{1f}1931","skip":true}),
            json!({"matchId":null}),
        )
    };
    for (way, method, path, sent) in [
        (
            Way::Web,
            Method::POST,
            format!("{web}/upload"),
            json!({"sizeBytes":9}),
        ),
        (
            Way::Web,
            Method::POST,
            web.into(),
            start(Way::Web, books, NONE),
        ),
        (Way::Web, Method::POST, format!("{web}/{id}/match"), choice),
        (
            Way::Web,
            Method::POST,
            format!("{web}/{id}/confirm"),
            Value::Null,
        ),
        (Way::Web, Method::DELETE, format!("{web}/{id}"), Value::Null),
        (
            Way::App,
            Method::POST,
            format!("{app}/uploads"),
            json!({"sizeBytes":9}),
        ),
        (
            Way::App,
            Method::POST,
            app.into(),
            start(Way::App, books, NONE),
        ),
        (Way::App, Method::PATCH, format!("{app}/{id}/rows/2"), row),
        (
            Way::App,
            Method::POST,
            format!("{app}/{id}/start"),
            Value::Null,
        ),
        (Way::App, Method::DELETE, format!("{app}/{id}"), Value::Null),
    ] {
        run.send(person, What(way, method, &path, None), sent).await;
    }
}

/// On a server that must not save, an import that stands still cannot be ended, so nobody is
/// told how it is.
async fn without_saving(run: &mut Run<'_>, reader: &Person<'_>, friend: &Person<'_>) {
    for books in [true, false] {
        for (n, state, age) in [
            (86, "ready", 2),
            (87, "matching", 2),
            (88, "running", 31),
            (89, "done, one failed", 2),
        ] {
            run.only(reader, books, n, state, age).await;
            show(run, reader, books, n).await;
        }
        // Of two with one moment it leaves the choice to the part that may save.
        run.only(reader, books, 82, "failed", 5).await;
        run.also(reader, books, 83, "failed, nothing known", 5)
            .await;
        run.get(reader, Way::Web, base(Way::Web, books)).await;
        run.get(
            reader,
            Way::App,
            &format!("{}/current", base(Way::App, books)),
        )
        .await;
        // Of somebody else. For books that is enough.
        run.only(friend, books, 84, "running", 31).await;
        run.only(reader, books, 86, "ready", 2).await;
        show(run, reader, books, 86).await;
        changes(run, reader, books, 86).await;
        for person in [reader, friend] {
            run.clear(person).await;
        }
    }
    run.look().await;
}

/// Every route, without a sign-in.
async fn nobody(run: &mut Run<'_>) {
    let id = id(true, 1);
    for books in [true, false] {
        let (web, app) = (base(Way::Web, books), base(Way::App, books));
        for (way, method, path) in [
            (Way::Web, Method::GET, web.to_owned()),
            (Way::Web, Method::GET, format!("{web}/{id}")),
            (Way::Web, Method::POST, web.to_owned()),
            (Way::Web, Method::POST, format!("{web}/upload")),
            (Way::Web, Method::POST, format!("{web}/{id}/match")),
            (Way::Web, Method::POST, format!("{web}/{id}/confirm")),
            (Way::Web, Method::DELETE, format!("{web}/{id}")),
            (Way::App, Method::GET, format!("{app}/current")),
            (Way::App, Method::GET, format!("{app}/{id}")),
            (Way::App, Method::GET, format!("{app}/{id}/rows")),
            (Way::App, Method::POST, app.to_owned()),
            (Way::App, Method::POST, format!("{app}/uploads")),
            (Way::App, Method::PATCH, format!("{app}/{id}/rows/2")),
            (Way::App, Method::POST, format!("{app}/{id}/start")),
            (Way::App, Method::DELETE, format!("{app}/{id}")),
        ] {
            let url = Answers::url(way, &path);
            let request = run
                .answers
                .client
                .request(method.clone(), format!("{URL}{url}"));
            let request = request.header("origin", ORIGIN).json(&json!({}));
            run.add(&format!("nobody {method} {url}"), request).await;
        }
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let stand_in = Arc::new(Storage::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(storage).with_state(stand_in.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (client, sign_ins) = (client(), database("auth", "AUTH_PARITY_DB_PASSWORD"));
    let server = async |paused, more: &[(&'static str, &'static str)]| {
        let settings = [&SETTINGS, more].concat();
        let server = start_with(&client, &sign_ins, paused, Some(&proxy), &settings).await;
        Setup {
            client: client.clone(),
            auth: PgPool::connect(&sign_ins).await.unwrap(),
            _server: server,
        }
    };
    let setup = server(false, &[]).await;
    let mut people = vec![];
    for id in [
        "import-reader",
        "import-friend",
        "import-books-web",
        "import-films-web",
        "import-books-app",
        "import-films-app",
        "import-again",
        "import-full",
        "import-often",
    ] {
        people.push(Person::sign_in(&client, &setup.auth, id, 1).await);
    }
    let [
        reader,
        friend,
        books_web,
        films_web,
        books_app,
        films_app,
        again,
        full,
        often,
    ] = &people[..]
    else {
        unreachable!()
    };
    BEGAN.set(Utc::now()).unwrap();
    let auth = PgPool::connect(&sign_ins).await.unwrap();
    let newest: NaiveDateTime = sqlx::query_scalar("SELECT imports_test.begin()")
        .fetch_one(&auth)
        .await
        .unwrap();
    let mut run = Run {
        answers: Answers::new(&client, &[], newest.and_utc(), &FIXTURE, each),
        auth: &auth,
        storage: stand_in,
        rows: vec![],
    };
    run.look().await;

    look_at_all(&mut run, reader, friend).await;
    stand_still(&mut run, reader, friend).await;
    for (person, way, books) in [
        (books_web, Way::Web, true),
        (films_web, Way::Web, false),
        (books_app, Way::App, true),
        (films_app, Way::App, false),
    ] {
        files(&mut run, person, way, books).await;
        confirm_and_remove(&mut run, person, way, books).await;
    }
    odd_requests(&mut run, books_web, books_app).await;
    choose_on_the_web(&mut run, books_web, films_web).await;
    for (person, books) in [(books_app, true), (films_app, false)] {
        choose_in_the_app(&mut run, person, books).await;
        repeats(&mut run, person, books).await;
    }
    without_hardcover(&mut run, friend, again).await;
    too_much(&mut run, full, often).await;
    of_somebody_else(&mut run, reader, friend).await;
    nobody(&mut run).await;

    // With a token of its own for Hardcover, a server lets everybody import books.
    drop(setup);
    let token = [("HARDCOVER_CATALOG_TOKEN", "synthetic")];
    let setup = server(false, &token).await;
    with_the_catalogue(&mut run, friend).await;
    drop(setup);
    let _paused = server(true, &[]).await;
    without_saving(&mut run, reader, friend).await;

    // No server took one of the imports that waited.
    let held = run.sql("release()").await;
    let held = held.as_object().unwrap();
    assert!(
        held.keys().all(|name| name.starts_with("held ")),
        "{held:?}"
    );
    assert_eq!(held.len(), 4, "{held:?}");
    run.answers
        .compare("imports", include_str!("imports_answers.json"));
}
