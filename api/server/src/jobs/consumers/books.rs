//! What every job of books asks Hardcover and what it leaves behind, whole: the requests in
//! their order, the files it stores, the jobs it adds and each row that is new or other than
//! before. `books.txt` holds it for one scenario after another, so a move of the code shows
//! any difference.
mod scenarios;
use super::*;
use crate::{integration_key::Key, jobs::hardcover::account::clock};
use chrono::{NaiveDateTime, Timelike, Utc};
use kamille_platform::{
    database::line::{Cut, Line},
    stored::difference,
};
use regex::{Captures, Regex};
use scenarios::SCENARIOS;
use std::{collections::HashMap, fmt::Write, sync::LazyLock};

/// One request, as Hardcover sees it.
struct Ask<'a> {
    /// The operation, `token` or `revoke`.
    what: &'a str,
    /// The variables of the operation, or the fields of the form.
    with: &'a Value,
    token: &'a str,
    /// Which step of the scenario asks, from 0.
    step: usize,
    /// How often this step has asked for the same before.
    before: usize,
}
impl Ask<'_> {
    fn id(&self, name: &str) -> i64 {
        self.with[name].as_i64().unwrap()
    }
}
enum Reply {
    Data(Value),
    Status(u16),
    Refused(u16, Value),
    /// With headers.
    Limits(u16, &'static [(&'static str, &'static str)], Value),
    /// A whole body of its own.
    Text(String),
    /// After this many seconds.
    Late(u64, Value),
    /// This happens in the database before the answer.
    Meanwhile(&'static str, Value),
}
use Reply::{Data, Late, Limits, Meanwhile, Refused, Status, Text};

#[derive(Clone, Copy)]
enum Work {
    Poll,
    /// A person asks for a sync.
    Sync,
    /// A person changes the shelf.
    Changed,
    /// Run the delayed job of this name now.
    Hurry(&'static str),
    Push(&'static str),
    Covers(&'static str),
    Catalog(&'static str),
    Warm,
    /// A person comes back from Hardcover, which sent them with a code. What is here is
    /// other than in the sealed packet of the website.
    Connect(&'static str),
    Disconnect,
    /// The same while something does not work. A job that is added here may try twice.
    Without(Fault, &'static Work),
    /// The same when something stops working with the first request of the job.
    Losing(Fault, &'static Work),
}
#[derive(Clone, Copy)]
enum Fault {
    /// The database goes away at these words of one connection.
    Database(Cut, &'static [&'static str]),
    /// Redis does not answer for the keys that let pushes wait.
    Hold,
    /// The queue takes no new job.
    Queue,
    /// The library jobs are switched off.
    Off,
}
impl Fault {
    fn text(self) -> String {
        match self {
            Self::Database(cut, words) => {
                let words: Vec<_> = words
                    .iter()
                    .map(|word| word.trim_matches(|c: char| c == '(' || c.is_control()))
                    .collect();
                let side = match cut {
                    Cut::Before => "before it hears",
                    Cut::After => "after it did",
                };
                format!("the database goes away {side} {}", words.join(" "))
            }
            Self::Hold => "Redis does not say whose pushes wait".into(),
            Self::Queue => "the queue takes no job".into(),
            Self::Off => "the library jobs are off".into(),
        }
    }
}
struct Scenario {
    name: &'static str,
    setup: &'static str,
    /// Each with SQL that runs before it.
    steps: &'static [(Work, &'static str)],
    /// The shelf at Hardcover during a step.
    shelf: fn(usize) -> Vec<Value>,
    /// What is answered in another way than that shelf would.
    other: fn(&Ask) -> Option<Reply>,
}

/// These wait for real between two requests. The second one takes longer than the 30 seconds
/// for which a worker holds a job, so it has to be held again.
const REAL: [&str; 2] = [
    "a first sync, nothing new, and then changes",
    "more changes than one push sends",
];

struct Running {
    scenario: &'static Scenario,
    step: usize,
    log: Vec<String>,
    before: HashMap<String, usize>,
    last: Option<(String, Instant)>,
    /// Who asked first.
    first: String,
}
/// Hardcover and the storage.
pub(super) struct Hardcover {
    faults: Faults,
    running: Mutex<Option<Running>>,
    /// The text of every operation, once.
    documents: Mutex<BTreeMap<String, String>>,
    owner: PgPool,
}
/// The switch of the library jobs. They look at it again for each job.
const SWITCH: &str = "KAMILLE_RUST_HARDCOVER";
/// Breaks one thing at a time, and repairs it after the step.
struct Faults {
    line: Line,
    redis: redis::aio::MultiplexedConnection,
    /// What the keys of the queue begin with.
    base: String,
    next: Mutex<Option<Fault>>,
    now: Mutex<Option<Broken>>,
}
enum Broken {
    Database(tokio::task::JoinHandle<()>),
    Hold,
    /// With the number of the last job.
    Queue(String),
    Off,
}
impl Faults {
    async fn begin(&self, fault: Fault) {
        let mut redis = self.redis.clone();
        let broken = match fault {
            Fault::Database(cut, words) => {
                let gone = self.line.cut(cut, words);
                Broken::Database(tokio::spawn(async move { drop(gone.await.unwrap()) }))
            }
            Fault::Hold => {
                redis::cmd("ACL")
                    .arg(&["SETUSER", "default", "resetkeys"])
                    .arg(format!("~{}:[^h]*", self.base))
                    .arg(format!("~{}:", self.base))
                    .arg(format!("~{}-*", self.base))
                    .exec_async(&mut redis)
                    .await
                    .unwrap();
                Broken::Hold
            }
            Fault::Queue => {
                // A new job gets the next number.
                let last = redis::cmd("GETSET")
                    .arg(format!("{}:id", self.base))
                    .arg("none")
                    .query_async(&mut redis)
                    .await
                    .unwrap();
                Broken::Queue(last)
            }
            Fault::Off => {
                // SAFETY: the test has one thread.
                unsafe { env::set_var(SWITCH, "0") };
                Broken::Off
            }
        };
        assert!(self.now.lock().unwrap().replace(broken).is_none());
    }
    /// Called with each request.
    async fn request(&self) {
        let next = self.next.lock().unwrap().take();
        if let Some(fault) = next {
            self.begin(fault).await;
        }
    }
    async fn end(&self) {
        assert!(
            self.next.lock().unwrap().is_none(),
            "no request, so nothing broke"
        );
        let mut redis = self.redis.clone();
        let broken = self.now.lock().unwrap().take();
        match broken {
            None => {}
            Some(Broken::Database(cut)) => {
                let cut = tokio::time::timeout(Duration::from_secs(5), cut).await;
                cut.expect("the line was not cut").unwrap();
            }
            Some(Broken::Hold) => {
                redis::cmd("ACL")
                    .arg(&["SETUSER", "default", "allkeys"])
                    .exec_async(&mut redis)
                    .await
                    .unwrap();
            }
            Some(Broken::Queue(last)) => {
                redis::cmd("SET")
                    .arg(format!("{}:id", self.base))
                    .arg(last)
                    .exec_async(&mut redis)
                    .await
                    .unwrap();
            }
            // SAFETY: as above.
            Some(Broken::Off) => unsafe { env::set_var(SWITCH, "1") },
        }
    }
}
fn merge(mut into: Value, more: &Value) -> Value {
    for (name, value) in more.as_object().unwrap() {
        into[name] = value.clone();
    }
    into
}
fn details(book: i64) -> Value {
    json!({"id":book,"title":format!("Book {book}"),"pages":100+book,"default_physical_edition_id":5000+book,
        "contributions":[{"author":{"name":format!("Author {book}")}}]})
}
/// A book on the shelf. It has the same values as the function `entry` of books.sql.
fn row(book: i64, more: Value) -> Value {
    let row = json!({"id":book+1000,"user_id":29,"book_id":book,"edition_id":null,"status_id":3,"rating":null,"review":null,
        "review_markdown":null,"review_has_spoilers":false,"private_notes":null,"owned":false,"privacy_setting_id":3,
        "date_added":"2026-01-01","updated_at":"2026-01-10T00:00:00Z","book":details(book),"user_book_reads":[]});
    merge(row, &more)
}
/// And as the function `read`.
fn read(book: i64, n: i64, more: Value) -> Value {
    let read = json!({"id":book*100+n,"edition_id":null,"started_at":"2026-01-02","finished_at":null,"finished_at_precision":null,
        "paused_at":null,"progress":null,"progress_pages":null,"progress_seconds":null});
    merge(read, &more)
}
fn no_rows(_: usize) -> Vec<Value> {
    vec![]
}
fn plain(_: &Ask) -> Option<Reply> {
    None
}

/// Hardcover with these books on the shelf. It takes every change, and the next request does
/// not show it.
fn library(ask: &Ask, rows: Vec<Value>) -> Value {
    let with = ask.with;
    let only = |keep: &dyn Fn(&Value) -> bool| -> Vec<Value> {
        let limit = with["limit"].as_u64().unwrap_or(1000) as usize;
        rows.iter()
            .filter(|row| keep(row))
            .take(limit)
            .cloned()
            .collect()
    };
    let among = |name: &str, id: &Value| with[name].as_array().unwrap().contains(id);
    let shelf = |rows: Vec<Value>| json!({"user_books":rows});
    let saved = |name: &str, id: i64, kind: &str, value: Value| json!({name:{"id":id,"error":null,kind:merge(value, &json!({"id":id}))}});
    let known = |id: i64| rows.iter().find(|row| row["id"] == id).cloned();
    match ask.what {
        "KamilleLibrary" => shelf(only(&|row| row["id"].as_i64() > with["after"].as_i64())),
        "GetLibraryChanges" => {
            let point = |at: &Value, id: &Value| (at.as_str().unwrap().to_owned(), id.as_i64());
            let after = point(&with["after"], &with["afterId"]);
            let mut changed = only(&|row| point(&row["updated_at"], &row["id"]) > after);
            changed.sort_by_key(|row| point(&row["updated_at"], &row["id"]));
            shelf(changed)
        }
        "KamilleReads" => {
            let after = with["after"].as_i64();
            let row = known(ask.id("userBookId")).unwrap();
            let later = row["later_reads"].as_array().into_iter().flatten();
            json!({"user_book_reads":later.filter(|read| read["id"].as_i64() > after).collect::<Vec<_>>()})
        }
        "KamilleBooksByIds" | "KamilleCatalogBooks" => {
            let ids = with["ids"].as_array().unwrap();
            json!({"books":ids.iter().map(|id| details(id.as_i64().unwrap())).collect::<Vec<_>>()})
        }
        "GetLibraryIds" => shelf(
            only(&|row| row["id"].as_i64() > with["after"].as_i64())
                .iter()
                .map(|row| json!({"id":row["id"]}))
                .collect(),
        ),
        "KamilleShelfByIds" | "KamilleShelfSnapshot" => {
            shelf(only(&|row| among("ids", &row["id"])))
        }
        "KamilleBooksOnShelf" => shelf(only(&|row| among("bookIds", &row["book_id"]))),
        "KamilleInsertUserBook" => {
            let book = with["object"]["book_id"].as_i64().unwrap();
            saved(
                "insert_user_book",
                book + 1000,
                "user_book",
                merge(row(book, json!({})), &with["object"]),
            )
        }
        "KamilleUpdateUserBook" => {
            let id = ask.id("id");
            let row = known(id).unwrap_or_else(|| row(id - 1000, json!({})));
            saved(
                "update_user_book",
                id,
                "user_book",
                merge(row, &with["object"]),
            )
        }
        "KamilleInsertUserBookRead" => saved(
            "insert_user_book_read",
            90_001 + ask.before as i64,
            "user_book_read",
            merge(read(0, 0, json!({"started_at":null})), &with["read"]),
        ),
        "KamilleUpdateUserBookRead" => {
            let id = ask.id("id");
            let row = known(id / 100 + 1000).unwrap();
            let reads = row["user_book_reads"].as_array().unwrap();
            let read = reads.iter().find(|read| read["id"] == id).unwrap();
            saved(
                "update_user_book_read",
                id,
                "user_book_read",
                merge(read.clone(), &with["object"]),
            )
        }
        "KamilleDeleteUserBook" => json!({"delete_user_book":{"id":with["id"],"error":null}}),
        "KamilleDeleteUserBookRead" => {
            json!({"delete_user_book_read":{"id":with["id"],"error":""}})
        }
        "KamilleCatalogEditions" => json!({"editions":[]}),
        what => json!({"unexpected":what}),
    }
}

impl Hardcover {
    pub(super) async fn answer(&self, what: &str, headers: &HeaderMap, body: &Value) -> Response {
        let header = |name| {
            headers
                .get(name)
                .map_or("", |value| value.to_str().unwrap())
        };
        let (name, with) = match what.strip_prefix("POST api.hardcover.app/v1/graphql ") {
            Some(operation) => (operation, &body["variables"]),
            None if what == "POST api.hardcover.app/oauth2/token" => ("token", body),
            None if what == "POST api.hardcover.app/oauth2/revoke" => ("revoke", body),
            // Nobody asks for anything else, and nobody goes where a redirect leads.
            None => {
                self.note(format!("asks {what}"));
                return StatusCode::NOT_FOUND.into_response();
            }
        };
        if let Some(text) = body["query"].as_str() {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut documents = self.documents.lock().unwrap();
            let old = documents.insert(name.into(), text.clone());
            assert!(old.is_none_or(|old| old == text), "two kinds of {name}");
        }
        assert_eq!(header("user-agent"), "Kamille/1.0");
        self.faults.request().await;
        let token = header("authorization");
        let reply = {
            let mut running = self.running.lock().unwrap();
            let running = running.as_mut().unwrap();
            running.log.push(format!("asks {name} {with} {token}"));
            // One request a second for each person, and a little less on a busy machine. Only
            // a new connection does not wait.
            if !["token", "revoke", "KamilleMe"].contains(&name) {
                let now = clock::now();
                let last = running.last.replace((token.into(), now));
                let soon = last
                    .is_some_and(|(of, at)| of == token && now - at < Duration::from_millis(500));
                assert!(!soon, "{name} came too soon");
            }
            if running.first.is_empty() {
                running.first = token.into();
            }
            let before = running.before.entry(name.into()).or_default();
            let ask = Ask {
                what: name,
                with,
                token: token.strip_prefix("Bearer ").unwrap_or(token),
                step: running.step,
                before: *before,
            };
            *before += 1;
            (running.scenario.other)(&ask)
                .unwrap_or_else(|| Data(library(&ask, (running.scenario.shelf)(ask.step))))
        };
        let graph = |data: Value| {
            if ["token", "revoke"].contains(&name) {
                data
            } else {
                json!({"data":data})
            }
        };
        let code = |code| StatusCode::from_u16(code).unwrap();
        match reply {
            Data(data) => Json(graph(data)).into_response(),
            Status(302) => (
                StatusCode::FOUND,
                [(header::LOCATION, "/api.hardcover.app/moved")],
            )
                .into_response(),
            Status(status) => code(status).into_response(),
            Refused(status, body) => (code(status), Json(body)).into_response(),
            Limits(status, limits, data) => {
                let mut reply = (code(status), Json(graph(data))).into_response();
                for (name, value) in limits {
                    reply.headers_mut().append(*name, value.parse().unwrap());
                }
                reply
            }
            Text(text) => text.into_response(),
            Late(seconds, data) => {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                Json(graph(data)).into_response()
            }
            Meanwhile(sql, data) => {
                sqlx::raw_sql(sql).execute(&self.owner).await.unwrap();
                Json(graph(data)).into_response()
            }
        }
    }
    fn note(&self, line: String) {
        self.running
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .log
            .push(line);
    }
}
/// The address of a cover says what happens to it.
struct Storage(Arc<Hardcover>);
impl Storage {
    /// The book gets a new cover at Hardcover while the old one is copied.
    async fn another(&self, old: &str) {
        sqlx::query("UPDATE public.books SET cover_source_url='https://assets.hardcover.app/new' WHERE cover_source_url LIKE '%'||$1||'%'")
            .bind(old)
            .execute(&self.0.owner)
            .await
            .unwrap();
    }
}
impl kamille_platform::cover_store::Covers for Storage {
    async fn cover(&self, url: &str) -> Option<(Value, Vec<u8>)> {
        self.0.note(format!("fetches {url}"));
        self.0.faults.request().await;
        if url.contains("moved") {
            self.another("moved").await;
        }
        let mime = if url.contains("png") {
            "image/png"
        } else {
            "image/jpeg"
        };
        let size = if url.contains("empty") { 0 } else { 4 };
        (!url.contains("missing")).then(|| {
            let meta = json!({"mime":mime,"size":size,"bucket":"test","region":"west","httpBase":"https://files.invalid/","cdnBase":"https://cdn.invalid/"});
            (meta, url.as_bytes()[url.len() - 4..].to_vec())
        })
    }
    async fn upload_cover(&self, key: &str, mime: &str, bytes: Vec<u8>) -> Option<Value> {
        let text = String::from_utf8(bytes).unwrap();
        self.0.note(format!("stores {key} {mime} {text}"));
        match text.as_str() {
            "full" => None,
            "half" => Some(json!({"small":11,"medium":0})),
            "swap" => {
                self.another("swap").await;
                Some(json!({"small":11,"medium":22}))
            }
            _ => Some(json!({"small":11,"medium":22})),
        }
    }
}
impl files::Store for Storage {
    fn bucket(&self) -> Option<String> {
        Some("test".into())
    }
    async fn erase(&self, _: &str) -> bool {
        panic!("no file is deleted")
    }
    async fn copy(&self, _: &str, _: &str) -> Result<files::Copies, files::MoveFailure> {
        panic!("no file is moved")
    }
}

/// Everything that a job of books reads or writes, with what names a row.
const TABLES: [(&str, &str, &str); 15] = [
    ("integration_accounts", "id", "account"),
    ("integration_credentials", "id", "keys"),
    ("integration_sync_state", "id", "state"),
    ("integration_sync_runs", "id", "run"),
    ("storage_files", "id", "file"),
    ("storage_file_variants", "variant", ""),
    ("storage_erasures", "id", "erasure"),
    ("books", "id", "book"),
    ("reading_entries", "id", "entry"),
    ("reading_sessions", "id", "read"),
    ("reading_links", "id", "link"),
    ("media_catalog_seeds", "external_id", ""),
    ("media_catalog_progress", "stream", ""),
    ("notifications", "id", "notice"),
    ("kamille_api_provider_jobs", "id", "ticket"),
];
type Rows = BTreeMap<(usize, String), Value>;

static ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}").unwrap());
/// What differs from run to run gets a name.
#[derive(Default)]
struct Names {
    ids: HashMap<String, String>,
    count: HashMap<&'static str, usize>,
    /// The jobs take the accounts in any order. The first one is always called `me`.
    swapped: bool,
}
impl Names {
    fn ids(&self, text: &str) -> String {
        let name = |found: &Captures| self.ids.get(&found[0]).cloned().unwrap_or("<id>".into());
        ID.replace_all(text, name).into_owned()
    }
    fn who(&self, text: &str) -> String {
        static WHO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(me|twin)\b").unwrap());
        let other = |found: &Captures| if &found[0] == "me" { "twin" } else { "me" };
        if self.swapped {
            WHO.replace_all(text, other).into_owned()
        } else {
            text.to_owned()
        }
    }
    fn text(&self, text: &str) -> String {
        static TIME: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?)(?:\+00:00|Z)?").unwrap()
        });
        let now = Utc::now().naive_utc();
        let tomorrow = now.date().and_time(chrono::NaiveTime::MIN) + chrono::Duration::days(1);
        let text = self.who(&self.ids(text));
        let text = TIME.replace_all(&text, |found: &Captures| {
            let at: NaiveDateTime = found[1].parse().unwrap();
            let minutes = (at - now).num_seconds() as f64 / 60.0;
            match minutes {
                _ if (at - tomorrow).num_seconds() == 0 => "<tomorrow>".into(),
                near if near.abs() < 3.5 => "<now>".into(),
                // A job takes less than that.
                near if near.abs() < 40.0 * 24.0 * 60.0 => {
                    format!("<now {:+} min>", (near / 5.0).round() * 5.0)
                }
                _ => found[0].to_owned(),
            }
        });
        let day = now.date();
        text.replace(&day.format("%Y/%m/%d").to_string(), "<today>")
            .replace(&day.to_string(), "<today>")
    }
    /// New rows get their names in the order of what is in them.
    fn meet(&mut self, rows: &Rows) {
        let remote: HashMap<&str, &Value> = rows
            .iter()
            .filter(|((table, _), _)| TABLES[*table].0 == "reading_links")
            .map(|(_, link)| (link["local_id"].as_str().unwrap(), &link["remote_id"]))
            .collect();
        for (at, (_, _, kind)) in TABLES
            .iter()
            .enumerate()
            .filter(|(_, table)| !table.2.is_empty())
        {
            let new = rows
                .iter()
                .filter(|((table, id), _)| *table == at && !self.ids.contains_key(id));
            let mut new: Vec<_> = new
                .map(|((_, id), row)| {
                    let link = remote
                        .get(id.as_str())
                        .map(|link| link.as_str().unwrap().to_owned());
                    (link, self.who(&self.ids(&row.to_string())), id.clone(), row)
                })
                .collect();
            new.sort_by(|a, b| (&a.0, &a.1, &a.2).cmp(&(&b.0, &b.1, &b.2)));
            let of = |id: &Value| {
                self.ids[id.as_str().unwrap()]
                    .trim_matches(['<', '>'])
                    .to_owned()
            };
            let named: Vec<_> = new
                .iter()
                .map(|(remote, _, id, row)| {
                    let user = row["user_id"].as_str().unwrap_or_default();
                    let mut name = match *kind {
                        "account" => format!("account of {user}"),
                        "keys" | "state" => format!("{kind} of {}", of(&row["account_id"])),
                        "book" => format!("book {}", row["hardcover_book_id"]),
                        "entry" => format!("{} of {user}", of(&row["book_id"])),
                        "read" if remote.is_some() => {
                            format!("read {} of {user}", remote.as_ref().unwrap())
                        }
                        "link" => format!("link of {}", of(&row["local_id"])),
                        _ => {
                            let n = self.count.entry(kind).or_default();
                            *n += 1;
                            format!("{kind} {n}")
                        }
                    };
                    // Somebody can add a book again that they removed.
                    while self
                        .ids
                        .values()
                        .any(|other| other[1..other.len() - 1] == name)
                    {
                        name += " again";
                    }
                    (id.clone(), format!("<{name}>"))
                })
                .collect();
            self.ids.extend(named);
        }
    }
}

struct Stage {
    rehearsal: Rehearsal,
    hardcover: Arc<Hardcover>,
    key: Key,
    names: Names,
    rows: Rows,
    lines: Vec<String>,
    /// Whose pushes wait, and for how many days.
    held: BTreeMap<&'static str, String>,
}
/// The first two words of a line and how many there are, when there are very many of them.
fn short(lines: Vec<String>) -> Vec<String> {
    let kind = |line: &String| line.splitn(5, ' ').take(4).collect::<Vec<_>>().join(" ");
    let mut count = HashMap::<String, usize>::new();
    for line in &lines {
        *count.entry(kind(line)).or_default() += 1;
    }
    let mut told = vec![];
    for line in lines {
        let kind = kind(&line);
        match count[&kind] {
            0 => {}
            n if n > 100 => {
                count.insert(kind.clone(), 0);
                told.push(format!("{kind} … {n} times"));
            }
            _ => told.push(line),
        }
    }
    told
}
impl Stage {
    async fn sql(&self, sql: &str) {
        let done = sqlx::raw_sql(sql).execute(&self.rehearsal.owner).await;
        done.unwrap_or_else(|error| panic!("{error} in {sql}"));
    }
    async fn connect(&self, who: &str) {
        let (access, iv) = self.key.seal(&format!("{who}-access")).unwrap();
        let (refresh, nonce) = self.key.seal(&format!("{who}-refresh")).unwrap();
        sqlx::query("WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,scopes,created_at,updated_at)
              VALUES($1,'hardcover','29','connected','{write:library,write:reviews}','2026-01-01','2026-01-01') RETURNING id),
             s AS (INSERT INTO public.integration_sync_state(account_id,created_at,updated_at) SELECT id,'2026-01-01','2026-01-01' FROM a)
            INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv,expires_at,created_at,updated_at)
             SELECT id,'oauth',$2,$3,$4,$5,(now() AT TIME ZONE 'UTC')+interval '1 hour','2026-01-01','2026-01-01' FROM a")
            .bind(who)
            .bind(access)
            .bind(iv)
            .bind(refresh)
            .bind(nonce)
            .execute(&self.rehearsal.owner)
            .await
            .unwrap();
    }
    async fn read(&self) -> Rows {
        let mut all = Rows::new();
        for (at, (table, id, _)) in TABLES.iter().enumerate() {
            let sql = format!("SELECT to_jsonb(t) FROM public.{table} t");
            let rows: Vec<Value> = sqlx::query_scalar(&sql)
                .fetch_all(&self.rehearsal.owner)
                .await
                .unwrap();
            for mut row in rows {
                let mut key = row[*id].as_str().unwrap().to_owned();
                if *table == "storage_file_variants" {
                    key = format!("{key} of {}", row["file_id"].as_str().unwrap());
                }
                for name in ["access_token", "refresh_token"] {
                    let (cipher, iv) = (format!("{name}_enc"), format!("{name}_iv"));
                    if let (Some(text), Some(nonce)) = (row[&cipher].as_str(), row[&iv].as_str()) {
                        row[&cipher] = json!(self.key.open(text, nonce).unwrap());
                        row.as_object_mut().unwrap().remove(&iv);
                    }
                }
                row.as_object_mut().unwrap().remove("created_at");
                all.insert((at, key), row);
            }
        }
        // The hour of a problem is that of the run.
        all
    }
    /// What is new, other or gone since the last time.
    async fn changes(&mut self) {
        let rows = self.read().await;
        self.names.meet(&rows);
        let mut lines = vec![];
        for ((at, id), row) in &rows {
            let (table, name) = (TABLES[*at].0, self.names.ids(id));
            let old = self.rows.get(&(*at, id.clone()));
            let fields = row
                .as_object()
                .unwrap()
                .iter()
                .filter(|(field, value)| match old {
                    Some(old) => old[*field] != **value,
                    None => {
                        !value.is_null() && !["id", "bucket", "region"].contains(&field.as_str())
                    }
                });
            let mut fields: serde_json::Map<_, _> =
                fields.map(|(k, v)| (k.clone(), v.clone())).collect();
            // With nothing to spare, the next turn is tomorrow. Less than 20 minutes before that
            // it is later, because every turn waits for 20 minutes.
            if TABLES[*at].0 == "media_catalog_progress" && row["quota_spare"] == 0 {
                let next: NaiveDateTime = row["next_at"].as_str().unwrap().parse().unwrap();
                let now = Utc::now().naive_utc();
                let wait = (next - now).num_minutes();
                if next.date() > now.date() && (19..=20).contains(&wait) {
                    fields["next_at"] = json!(next.date().and_time(chrono::NaiveTime::MIN));
                }
            }
            if fields.is_empty() {
                continue;
            }
            let sign = if old.is_some() { '~' } else { '+' };
            let line = format!("{sign} {table} {name} {}", Value::Object(fields));
            lines.push((*at, self.names.text(&line)));
        }
        for (at, id) in self.rows.keys().filter(|key| !rows.contains_key(*key)) {
            let line = format!("- {} {id}", TABLES[*at].0);
            lines.push((*at, self.names.text(&line)));
        }
        lines.sort();
        self.lines
            .extend(lines.into_iter().map(|(_, line)| format!("  {line}")));
        let problems: Option<Value> = sqlx::query_scalar("SELECT jsonb_object_agg(name,n) FROM (SELECT name,sum(count) n FROM public.app_problems GROUP BY name) p")
            .fetch_one(&self.rehearsal.owner)
            .await
            .unwrap();
        if let Some(problems) = problems {
            self.lines.push(format!("  problems so far {problems}"));
        }
        self.rows = rows;
    }
    /// Wait until no job of books runs or is about to. Keep each that ended or waits since
    /// the last time.
    async fn jobs(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let (mut busy, mut found) = (false, vec![]);
            for name in ["hardcover-poll", "media-catalog-warm"] {
                let queue = self.rehearsal.queue(name);
                let states = [
                    "waiting",
                    "prioritized",
                    "active",
                    "delayed",
                    "completed",
                    "failed",
                ];
                for job in queue.get_jobs(&states, 0, -1, true).await.unwrap() {
                    if job.repeat_job_key().is_some() {
                        continue;
                    }
                    let state = job.get_state().await.unwrap();
                    let key = (queue.name().to_owned(), job.id().to_owned(), state);
                    busy |= !matches!(
                        state,
                        JobState::Completed | JobState::Failed | JobState::Delayed
                    );
                    if !self.rehearsal.known.contains(&key) {
                        let id = job.id().parse::<u64>().unwrap();
                        found.push((id, key, job));
                    }
                }
            }
            if busy {
                assert!(Instant::now() < deadline, "a job does not end");
                tokio::time::sleep(Duration::from_millis(40)).await;
                continue;
            }
            self.names.swapped = {
                let running = self.hardcover.running.lock().unwrap();
                running.as_ref().unwrap().first.starts_with("Bearer twin")
            };
            found.sort_by_key(|(id, ..)| *id);
            for (_, key, job) in found {
                let state = key.2;
                self.rehearsal.known.insert(key);
                // It may have ended since the list was read.
                let job = self
                    .rehearsal
                    .queue(job.name())
                    .get_job(job.id())
                    .await
                    .unwrap()
                    .unwrap();
                let mut options = json!(job.opts());
                options.as_object_mut().unwrap().remove("timestamp");
                let result = match state {
                    JobState::Completed => format!("returns {}", job.returnvalue()),
                    JobState::Failed => format!("fails: {}", job.failed_reason()),
                    _ => format!("waits for {} ms", job.delay()),
                };
                let line = format!(
                    "  {} {} {options} on try {} {result}",
                    job.name(),
                    job.data(),
                    job.attempts_made()
                );
                self.lines.push(self.names.text(&line));
            }
            return;
        }
    }
    async fn step(&mut self, work: Work, before: &'static str) {
        if !before.is_empty() {
            self.sql(before).await;
            self.rows = self.read().await;
            self.names.meet(&self.rows);
        }
        let first = self.lines.len() + 1;
        let (work, fault, later) = match work {
            Work::Without(fault, work) => (*work, Some(fault), false),
            Work::Losing(fault, work) => (*work, Some(fault), true),
            work => (work, None, false),
        };
        let mut title: String = match work {
            Work::Poll => "The poll".into(),
            Work::Sync => "A sync that the person asks for".into(),
            Work::Changed => "A change of the shelf".into(),
            Work::Hurry(name) => format!("The {name} that waits"),
            Work::Push(_) => "A push".into(),
            Work::Covers(_) => "The covers".into(),
            Work::Catalog(_) => "A page of the catalogue".into(),
            Work::Warm => "The next batch of the catalogue".into(),
            Work::Connect("{}") => "A new connection".into(),
            Work::Connect(other) => format!("A new connection with {other}"),
            Work::Disconnect => "The end of the connection".into(),
            Work::Without(..) | Work::Losing(..) => panic!("one fault at a time"),
        };
        if let Some(fault) = fault {
            let when = if later { "and then" } else { "while" };
            title += &format!(", {when} {}", fault.text());
        }
        self.lines.push(title);
        let faults = &self.hardcover.faults;
        match fault {
            Some(fault) if later => *faults.next.lock().unwrap() = Some(fault),
            Some(fault) => faults.begin(fault).await,
            None => {}
        }
        let twice = fault.is_some();
        let parse = |data: &str| serde_json::from_str::<Value>(data).unwrap();
        match work {
            Work::Poll => self.add("hardcover-poll", json!({}), twice).await,
            Work::Push(data) => self.add("hardcover-push", parse(data), twice).await,
            Work::Covers(data) => self.add("hardcover-covers", parse(data), twice).await,
            Work::Catalog(data) => self.add("hardcover-catalog", parse(data), twice).await,
            Work::Without(..) | Work::Losing(..) => {}
            Work::Warm => self.add("media-catalog-warm", json!({}), twice).await,
            Work::Hurry(name) => {
                self.rehearsal
                    .known
                    .retain(|(_, _, state)| *state != JobState::Delayed);
                self.rehearsal.hurry(name).await;
            }
            Work::Changed => {
                self.sql("INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload) VALUES(gen_random_uuid(),'me','hardcover-push','{}')")
                    .await;
                self.empty("kamille_api_media_jobs").await;
            }
            Work::Connect(other) => {
                let id = uuid::Uuid::new_v4();
                let data = json!({"code":"once","verifier":"v".repeat(43)});
                let packet = json!({"provider":"hardcover","user":"me","id":id,"operation":"link","data":data});
                self.ticket(id, "link", Some(merge(packet, &parse(other))))
                    .await;
            }
            Work::Disconnect => self.ticket(uuid::Uuid::new_v4(), "unlink", None).await,
            Work::Sync => {
                self.sql("INSERT INTO public.kamille_api_sync_jobs(account_id,generation,reason,requested_at)
                    SELECT id,gen_random_uuid(),'manual',now()-CASE user_id WHEN 'last' THEN interval '0' ELSE interval '1 minute' END
                    FROM public.integration_accounts WHERE status='connected'")
                    .await;
                self.empty("kamille_api_sync_jobs").await;
            }
        }
        self.jobs().await;
        self.hardcover.faults.end().await;
        let mut log = {
            let mut running = self.hardcover.running.lock().unwrap();
            let running = running.as_mut().unwrap();
            running.step += 1;
            running.before.clear();
            running.last = None;
            std::mem::take(&mut running.log)
        };
        // Its parts do not wait for each other.
        if matches!(work, Work::Warm) {
            log.sort();
        }
        self.changes().await;
        self.holds().await;
        let log: Vec<_> = log
            .iter()
            .map(|line| format!("  {}", self.names.text(line)))
            .collect();
        // The requests come first, although only the rows give them their names.
        self.lines.splice(first..first, log);
        let lines = self.lines.split_off(first);
        self.lines.extend(short(lines));
    }
    async fn add(&self, name: &str, data: Value, twice: bool) {
        if !twice {
            return self.rehearsal.add(name, data).await;
        }
        let queue = self.rehearsal.queue(name);
        let job = queue.add(name, data).attempts(2);
        job.backoff(bullmq::types::BackoffStrategy::Fixed(60_000))
            .await
            .unwrap();
    }
    /// For how long pushes wait after an answer that cannot be true.
    async fn holds(&mut self) {
        let faults = &self.hardcover.faults;
        for user in ["me", "twin"] {
            let left: i64 = redis::cmd("TTL")
                .arg(format!("{}:hardcover-hold:{user}", faults.base))
                .query_async(&mut faults.redis.clone())
                .await
                .unwrap();
            let days = match left {
                -2 => "no more".into(),
                -1 => "for ever".into(),
                left => format!("for {:.0} days", left as f64 / 86400.0),
            };
            let before = self.held.insert(user, days.clone());
            if before.as_ref().map_or(left != -2, |before| *before != days) {
                let line = format!("  pushes of {user} wait {days}");
                self.lines.push(self.names.text(&line));
            }
        }
    }
    /// What the website leaves for the worker when a person connects or disconnects.
    async fn ticket(&self, id: uuid::Uuid, operation: &str, packet: Option<Value>) {
        let sealed = packet.map(|packet| self.key.seal(&packet.to_string()).unwrap());
        let (cipher, nonce) = sealed.unzip();
        sqlx::query("INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce) VALUES($1,'me','hardcover',$2,$3,$4)")
            .bind(id)
            .bind(operation)
            .bind(cipher)
            .bind(nonce)
            .execute(&self.rehearsal.owner)
            .await
            .unwrap();
        let waiting = "kamille_api_provider_jobs WHERE outcome IS NULL";
        self.empty(waiting).await;
        // A connection is gone before Hardcover hears of it, so let somebody without one leave
        // after that. And a new one asks for a sync, which ends before the next one starts.
        self.sql("INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation) VALUES(gen_random_uuid(),'last','todoist','unlink')")
            .await;
        self.empty(waiting).await;
        self.sql("DELETE FROM public.kamille_api_provider_jobs WHERE user_id='last';
            INSERT INTO public.kamille_api_sync_jobs(account_id,generation,reason)
             SELECT id,gen_random_uuid(),'manual' FROM public.integration_accounts
             WHERE user_id='last' AND EXISTS(SELECT FROM public.integration_accounts WHERE user_id='me' AND status='connected')")
            .await;
        self.empty("kamille_api_sync_jobs").await;
    }
    /// Wait until a pump has taken every row.
    async fn empty(&self, table: &str) {
        let deadline = Instant::now() + Duration::from_secs(90);
        let sql = format!("SELECT count(*) FROM public.{table}");
        while sqlx::query_scalar::<_, i64>(&sql)
            .fetch_one(&self.rehearsal.owner)
            .await
            .unwrap()
            > 0
        {
            assert!(Instant::now() < deadline, "{table} is not empty");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    async fn play(&mut self, scenario: &'static Scenario) -> Vec<String> {
        // Only a failed test shows it.
        eprintln!("{}", scenario.name);
        // No hour and so no day may end in between: a count is for an hour.
        while (Utc::now().minute(), Utc::now().second()) >= (59, 0) {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        self.sql("SELECT books_test.start()").await;
        self.connect("me").await;
        let two = scenario.name.starts_with("two accounts");
        if two {
            self.connect("twin").await;
        }
        self.sql(scenario.setup).await;
        self.names = Names::default();
        self.held.clear();
        self.rows = self.read().await;
        self.names.meet(&self.rows);
        *self.hardcover.running.lock().unwrap() = Some(Running {
            scenario,
            step: 0,
            log: vec![],
            before: HashMap::new(),
            last: None,
            first: String::new(),
        });
        self.lines = vec![format!("# {}", scenario.name)];
        for (work, before) in scenario.steps {
            self.step(*work, before).await;
        }
        for name in ["hardcover-poll", "media-catalog-warm"] {
            let queue = self.rehearsal.queue(name);
            for job in queue.get_jobs(&["delayed"], 0, -1, true).await.unwrap() {
                if job.repeat_job_key().is_none() {
                    if let Some(same) = &job.opts().deduplication {
                        queue
                            .remove_deduplication_key(&same.id, job.id())
                            .await
                            .unwrap();
                    }
                    queue.remove(job.id()).await.unwrap();
                }
            }
        }
        let queue = self.rehearsal.queue("hardcover-push");
        for user in ["me", "twin"] {
            redis::cmd("DEL")
                .arg(format!("{}:hardcover-hold:{user}", queue.keys().base()))
                .query_async::<()>(&mut queue.connection().connection())
                .await
                .unwrap();
        }
        std::mem::take(&mut self.lines)
    }
}

#[tokio::test]
#[ignore = "isolated database, local Redis and local services only"]
async fn books_jobs_answer() {
    assert!(schedules::standalone());
    only_here("/0", "/km_books_jobs");
    let owner: url::Url = env::var("JOBS_OWNER_URL").unwrap().parse().unwrap();
    assert_eq!(
        (owner.host_str(), owner.path()),
        (Some("127.0.0.1"), "/km_books_jobs")
    );
    let caught = trap().await;
    let owner = PgPoolOptions::new()
        .max_connections(4)
        .after_connect(|db, _| {
            Box::pin(async move {
                sqlx::query("SET timezone='UTC'")
                    .execute(db)
                    .await
                    .map(|_| ())
            })
        })
        .connect(owner.as_str())
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("books.sql"))
        .execute(&owner)
        .await
        .unwrap();
    let conn = RedisConnectionOptions::new().url(env::var("REDIS_URL").unwrap());
    postpone(&conn).await;
    let mut queues = BTreeMap::new();
    for name in schedules::QUEUES {
        queues.insert(name, schedules::connect(name, &conn).await.unwrap());
    }
    // The workers reach the database by a line that can be cut. They say every query whole
    // each time, so that a word of it is always heard.
    const DATABASE: &str = "KAMILLE_JOBS_DATABASE_URL";
    let line = Line::to(&env::var(DATABASE).unwrap()).await;
    let mut database: url::Url = line.url().parse().unwrap();
    database
        .query_pairs_mut()
        .append_pair("statement-cache-capacity", "0");
    // SAFETY: the test has one thread.
    unsafe { env::set_var(DATABASE, database.as_str()) };
    let redis = redis::Client::open(env::var("REDIS_URL").unwrap()).unwrap();
    let faults = Faults {
        line,
        redis: redis.get_multiplexed_async_connection().await.unwrap(),
        base: queues["kamille"].keys().base().to_string(),
        next: Mutex::default(),
        now: Mutex::default(),
    };
    let hardcover = Arc::new(Hardcover {
        faults,
        running: Mutex::default(),
        documents: Mutex::default(),
        owner: owner.clone(),
    });
    let outside = Arc::new(Outside {
        books: Some(hardcover.clone()),
        ..Default::default()
    });
    let services = serve(outside.clone()).await;
    let runtime = start(Some(NoPlans), Storage(hardcover.clone()))
        .await
        .unwrap()
        .expect("the workers are off");
    let mut stage = Stage {
        rehearsal: Rehearsal {
            queues,
            owner,
            outside,
            known: HashSet::new(),
            ran: BTreeSet::new(),
        },
        hardcover: hardcover.clone(),
        key: Key::load().unwrap(),
        names: Names::default(),
        rows: Rows::new(),
        lines: vec![],
        held: BTreeMap::new(),
    };
    let mut found = String::new();
    // To look at some of them quickly. With it, the test never passes.
    let only = env::var("BOOKS_ONLY").ok();
    let chosen = SCENARIOS.iter().filter(|s| {
        only.as_ref()
            .is_none_or(|only| s.name.contains(only.as_str()))
    });
    assert!(
        REAL.iter()
            .all(|real| SCENARIOS.iter().any(|s| s.name == *real))
    );
    for scenario in chosen {
        // In most of them the clock only jumps, which the check in `answer` still sees: 300
        // pauses would take five minutes.
        clock::skip_pauses(!REAL.contains(&scenario.name));
        for line in stage.play(scenario).await {
            writeln!(found, "{line}").unwrap();
        }
    }
    writeln!(found, "# what the operations are").unwrap();
    for text in hardcover.documents.lock().unwrap().values() {
        writeln!(found, "{text}").unwrap();
    }
    assert_eq!(*caught.lock().unwrap(), Vec::<String>::new());
    runtime.stop().await;
    services.abort();
    let stored = include_str!("books.txt");
    if found != stored {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/tmp");
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(format!("{folder}/books-jobs.txt"), &found).unwrap();
        panic!(
            "The jobs ask or leave something else. Compare {folder}/books-jobs.txt with consumers/books.txt.\n{}",
            difference(stored, &found)
        );
    }
}
