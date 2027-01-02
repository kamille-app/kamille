//! What the jobs of the imports ask Hardcover and TMDB and what they leave in the database and
//! in the queue, for one situation after another. `import_jobs/*.txt` hold it, a line for each
//! request, each queued job and each row that came, changed or went, so a move of the code
//! shows any difference. `scripts/queue-maintenance.sh` prepares the database.
mod films;
mod names;
mod reading;

use super::{consumers, effects, hardcover, imports, schedules, tmdb};
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use bullmq::{Job, Queue, options::RedisConnectionOptions};
use hardcover::account::clock;
use kamille_platform::{integration_key::Key, outside, settings, stored};
use names::{Clock, Names};
use serde_json::{Map, Value, json};
use sqlx::{PgPool, Row, postgres::PgPoolOptions};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    env,
    fmt::Write,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::watch, time::Instant};

/// Everything that the jobs read or write, parents first.
const TABLES: [&str; 15] = [
    "integration_accounts",
    "books",
    "screen_titles",
    "kamille_import_dispatch",
    "reading_imports",
    "reading_entries",
    "reading_sessions",
    "watching_imports",
    "watching_import_films",
    "watch_entries",
    "watch_logs",
    "kamille_api_media_jobs",
    "notifications",
    "push_budgets",
    "app_problems",
];
/// Of a longer list or of more rows of one table only the first and the last are shown.
const WHOLE: usize = 20;

#[derive(Clone, Copy)]
enum Step {
    /// Hand the imports that wait over to the queue.
    HandOver,
    /// Run the job that came into the queue first.
    Next,
    /// The same job again, because it failed.
    Again,
    /// The next job, or else the same one again, and no other try comes after this one.
    Last,
    /// The same try again, as though nobody knew that it was done.
    Twice,
    /// A job with this name and data that nobody added.
    Odd(&'static str, &'static str),
    /// The same while the queue takes no job.
    NoQueue(&'static Step),
    /// The same with the push notifications off.
    NoPush(&'static Step),
}
use Step::{Again, HandOver, Last, Next, NoPush, NoQueue, Odd, Twice};
impl Step {
    fn text(self) -> String {
        match self {
            HandOver => "What waits goes to the queue".into(),
            Next => "The next job".into(),
            Again => "The same job again".into(),
            Last => "The job for the last time".into(),
            Twice => "The same try twice".into(),
            Odd(name, data) => format!("{name} {data}"),
            NoQueue(step) => format!("{} while the queue takes no job", step.text()),
            NoPush(step) => format!("{} with push off", step.text()),
        }
    }
}

/// One request, as the stand-in for the services sees it.
struct Ask<'a> {
    /// The operation of Hardcover or the address at TMDB, as in `search/movie`.
    what: &'a str,
    /// The variables of the operation, or the query.
    with: &'a Value,
    /// Which step of the situation asks, from 0.
    step: usize,
    /// How often this step has asked for exactly this before.
    before: usize,
}
impl Ask<'_> {
    fn list(&self, name: &str) -> Vec<&Value> {
        self.with[name].as_array().unwrap().iter().collect()
    }
}
enum Reply {
    Data(Value),
    Status(u16),
    /// An answer of Hardcover without data.
    Refused(Value),
    Broken,
    /// Something that happens in the database before this answer comes.
    Meanwhile(&'static str, Value),
}
use Reply::{Broken, Data, Meanwhile, Refused, Status};

struct Situation {
    name: &'static str,
    /// What there is before the first step, besides `people.sql`.
    setup: &'static str,
    /// Each with SQL that runs before it.
    steps: &'static [(Step, &'static str)],
    answer: fn(&Ask) -> Option<Reply>,
}

/// What the stand-in knows while a situation is played.
struct Running {
    clock: Clock,
    answer: fn(&Ask) -> Option<Reply>,
    step: usize,
    asked: Vec<Value>,
    before: HashMap<String, usize>,
    /// When Hardcover was asked last in this step.
    last: Option<Instant>,
    /// What can never be in a stored file. This way the rest of the situations still runs.
    wrong: Vec<String>,
}
#[derive(Clone)]
struct Service {
    running: Arc<Mutex<Option<Running>>>,
    /// The database, for what happens meanwhile.
    owner: PgPool,
    /// The text of every operation, once.
    documents: Arc<Mutex<BTreeMap<String, String>>>,
    /// How many requests came for each film.
    pairs: watch::Sender<HashMap<String, usize>>,
}

async fn stand_in(State(service): State<Service>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let address = parts.uri.path().trim_start_matches('/');
    let token = parts.headers.get("authorization");
    let token = token.map_or("", |v| v.to_str().unwrap());
    let books = address == "api.hardcover.app/v1/graphql";
    let (what, with) = if books {
        let text = body["query"].as_str().unwrap_or_default();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = text.split([' ', '(']).nth(1).unwrap_or_default().to_owned();
        service.documents.lock().unwrap().insert(name.clone(), text);
        (name, body["variables"].clone())
    } else {
        let query = url::form_urlencoded::parse(parts.uri.query().unwrap_or_default().as_bytes());
        let query: BTreeMap<String, String> = query.into_owned().collect();
        let what = address.strip_prefix("api.themoviedb.org/3/");
        (what.unwrap_or(address).to_owned(), json!(query))
    };
    // A film is looked for among the films and among the shows at the same time, and if one of
    // them fails, the job does not wait for the other. So both are here before one is answered.
    let both = (!books && what != "search/multi").then(|| with["query"].to_string());
    let arrived = both.as_ref().map_or(0, |film| {
        let mut number = 0;
        service.pairs.send_modify(|pairs| {
            let arrived = pairs.entry(film.clone()).or_default();
            *arrived += 1;
            number = *arrived;
        });
        number
    });
    let (reply, sql) = {
        let mut running = service.running.lock().unwrap();
        let running = running.as_mut().unwrap();
        let mut asked = json!({"ask":what,"token":token});
        if with.as_object().is_some_and(|with| !with.is_empty()) {
            asked["with"] = with.clone();
        }
        let before = running.before.entry(format!("{what} {with}")).or_default();
        let ask = Ask {
            what: &what,
            with: &with,
            step: running.step,
            before: *before,
        };
        *before += 1;
        if books {
            // Hardcover allows one request a second.
            let now = clock::now();
            let pause = running.last.map(|last| now - last);
            if pause.is_some_and(|pause| pause < Duration::from_secs(1)) {
                running.wrong.push("TOO SOON AFTER THE LAST REQUEST".into());
            }
            running.last = Some(now);
        }
        let reply = (running.answer)(&ask).unwrap_or_else(|| {
            running.wrong.push(format!("NO ANSWER FOR {asked}"));
            Status(501)
        });
        // The two come in any order.
        let first = running.asked.last().is_some_and(|last| {
            what == "search/movie" && last["ask"] == "search/tv" && arrived % 2 == 0
        });
        let place = running.asked.len() - usize::from(first);
        running.asked.insert(place, asked);
        let sql = match &reply {
            Meanwhile(sql, _) => running.clock.fill(sql),
            _ => String::new(),
        };
        (reply, sql)
    };
    if let Some(film) = both {
        let all = arrived.next_multiple_of(2);
        let mut pairs = service.pairs.subscribe();
        pairs.wait_for(|pairs| pairs[&film] >= all).await.unwrap();
    }
    if !sql.is_empty() {
        sqlx::raw_sql(&sql).execute(&service.owner).await.unwrap();
    }
    match reply {
        Data(data) | Meanwhile(_, data) => {
            let data = if books { json!({"data":data}) } else { data };
            Json(data).into_response()
        }
        Refused(data) => Json(data).into_response(),
        Status(status) => (StatusCode::from_u16(status).unwrap(), "{}").into_response(),
        Broken => "<html>".into_response(),
    }
}

type Rows = HashMap<&'static str, BTreeMap<String, Map<String, Value>>>;
async fn read(owner: &PgPool) -> Rows {
    let mut all = HashMap::new();
    for table in TABLES {
        let sql = format!("SELECT to_jsonb(t) FROM public.{table} t");
        let found: Vec<Value> = sqlx::query_scalar(&sql).fetch_all(owner).await.unwrap();
        let mut rows = BTreeMap::new();
        for row in found {
            let Value::Object(mut row) = row else {
                unreachable!()
            };
            row.retain(|_, value| !value.is_null());
            rows.insert(named_by(&row).1.to_string(), row);
        }
        all.insert(table, rows);
    }
    all
}
fn named_by(row: &Map<String, Value>) -> (&'static str, &Value) {
    let name = if row.contains_key("id") {
        "id"
    } else {
        "user_id"
    };
    (name, &row[name])
}
/// A new row is shown whole, and of one that changed what is different.
fn changes(old: &Rows, new: &Rows, names: &mut Names) -> Vec<String> {
    let mut lines = vec![];
    for table in TABLES {
        let (old, new) = (&old[table], &new[table]);
        let key = |row| {
            let (name, value) = named_by(row);
            Map::from_iter([(name.to_owned(), value.clone())])
        };
        let (mut came, mut changed) = (vec![], vec![]);
        for (id, row) in new {
            let Some(before) = old.get(id) else {
                came.push(json!(row));
                continue;
            };
            if before == row {
                continue;
            }
            let mut fields = key(row);
            let other = row.iter().filter(|(name, v)| before.get(*name) != Some(v));
            fields.extend(other.map(|(name, v)| (name.clone(), v.clone())));
            let empty = before.keys().filter(|name| !row.contains_key(*name));
            fields.extend(empty.map(|name| (name.clone(), Value::Null)));
            changed.push(json!(fields));
        }
        let gone = old.iter().filter(|(id, _)| !new.contains_key(*id));
        let gone = gone.map(|(_, row)| json!(key(row))).collect();
        for (sign, mut rows) in [("-", gone), ("~", changed), ("+", came)] {
            names.sort(&mut rows);
            let count = rows.len();
            for (place, mut row) in rows.into_iter().enumerate() {
                if count > WHOLE && place > 0 && place + 1 < count {
                    continue;
                }
                let of = match count > WHOLE {
                    true => format!(" {} of {count}", place + 1),
                    false => String::new(),
                };
                names.replace(&mut row);
                lines.push(format!("  {sign} {table}{of} {row}"));
            }
        }
    }
    lines
}

/// A job as the queue gives it to a worker.
#[derive(Clone)]
struct Held {
    name: String,
    data: Value,
    options: String,
    /// How often it has been tried before.
    tries: u32,
}
impl Held {
    fn of(job: &Job) -> Self {
        Self {
            name: job.name().into(),
            data: job.data().clone(),
            options: serde_json::to_string(job.opts()).unwrap(),
            tries: 0,
        }
    }
    fn odd(name: &str, data: Value) -> Self {
        Self {
            name: name.into(),
            data,
            options: r#"{"attempts":3}"#.into(),
            tries: 0,
        }
    }
    fn job(&self) -> Job {
        let fields = [
            ("name", self.name.clone()),
            ("data", self.data.to_string()),
            ("opts", self.options.clone()),
            ("atm", self.tries.to_string()),
        ];
        let fields = fields.map(|(name, value)| (name.to_owned(), value));
        Job::from_redis_hash("1", &HashMap::from(fields)).unwrap()
    }
}

struct Stage {
    owner: PgPool,
    worker: PgPool,
    queue: Arc<Queue>,
    push: Queue,
    service: Service,
    /// The requests that were not for the stand-in.
    outside: Arc<Mutex<Vec<String>>>,
}
impl Stage {
    async fn sql(&self, clock: &Clock, sql: &str) {
        let sql = clock.fill(sql);
        sqlx::raw_sql(&sql).execute(&self.owner).await.unwrap();
    }

    async fn hand_over(&self) -> Value {
        let pump = effects::Pump::imports(self.worker.clone(), self.queue.clone());
        // One that it takes is not due any more, also before it is in the queue. The pump stops
        // after that.
        let due = "SELECT count(*) FROM kamille_import_dispatch WHERE available_at<=now()";
        let emptied = async {
            let due = async || {
                sqlx::query_scalar::<_, i64>(due)
                    .fetch_one(&self.owner)
                    .await
            };
            while due().await.unwrap() > 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let done = tokio::time::timeout(Duration::from_secs(30), emptied).await;
        pump.stop().await;
        json!(done.map_or("some stay", |()| "nothing waits"))
    }

    async fn work(&self, held: &Held, push: bool) -> Value {
        let (db, queue, job) = (&self.worker, &self.queue, held.job());
        let done = if held.name.starts_with("goodreads-") {
            imports::books(db, queue, &self.push, push, &job).await
        } else {
            tmdb::letterboxd::run(db, queue, &self.push, push, &job).await
        };
        match done {
            Ok(value) => value,
            Err(bullmq::Error::Unrecoverable(text)) => json!({"gives up":text}),
            Err(error) => json!({"fails":error.to_string()}),
        }
    }

    /// Without the next number the queue takes no new job.
    async fn queue_takes(&self, jobs: bool) {
        let mut redis = self.queue.connection().connection();
        let number = format!("bull:{}:id", schedules::PRIMARY);
        let command = if jobs {
            redis::cmd("DEL").arg(number).to_owned()
        } else {
            redis::cmd("SET").arg(number).arg("none").to_owned()
        };
        command.exec_async(&mut redis).await.unwrap();
    }

    async fn play(&self, situation: &Situation) -> Vec<String> {
        let clock = Clock::now();
        self.sql(&clock, include_str!("import_jobs/people.sql"))
            .await;
        for (user, token) in [("me", "first"), ("other", "other")] {
            let (token, iv) = Key::load().unwrap().seal(token).unwrap();
            let sql = "UPDATE integration_credentials c SET access_token_enc=$2,access_token_iv=$3
                FROM integration_accounts a WHERE a.id=c.account_id AND a.user_id=$1";
            let update = sqlx::query(sql).bind(user).bind(token).bind(iv);
            update.execute(&self.owner).await.unwrap();
        }
        *self.service.running.lock().unwrap() = Some(Running {
            clock: clock.clone(),
            answer: situation.answer,
            step: 0,
            asked: vec![],
            before: HashMap::new(),
            last: None,
            wrong: vec![],
        });
        self.service.pairs.send_modify(HashMap::clear);
        self.sql(&clock, situation.setup).await;
        let mut names = Names::new(&clock);
        let mut lines = vec![format!("# {}", situation.name)];
        let (mut jobs, mut last) = (VecDeque::new(), None);
        for (number, (step, before)) in situation.steps.iter().enumerate() {
            // What was there before belongs to the setup and not to the job.
            self.sql(&clock, before).await;
            let old = read(&self.owner).await;
            {
                let mut running = self.service.running.lock().unwrap();
                let running = running.as_mut().unwrap();
                (running.step, running.last) = (number, None);
                running.before.clear();
            }
            let (mut inner, mut push) = (*step, true);
            loop {
                inner = match inner {
                    NoQueue(step) => {
                        self.queue_takes(false).await;
                        *step
                    }
                    NoPush(step) => {
                        push = false;
                        *step
                    }
                    _ => break,
                }
            }
            names.step();
            let held: Option<Held> = match inner {
                HandOver | NoQueue(_) | NoPush(_) => None,
                Next => jobs.pop_front(),
                Last if !jobs.is_empty() => jobs.pop_front(),
                Again | Last | Twice => last.clone(),
                Odd(name, data) => Some(Held::odd(
                    name,
                    serde_json::from_str(&clock.fill(data)).unwrap(),
                )),
            };
            let held = held.map(|mut held| {
                let attempts = held.job().opts().attempts.unwrap();
                match inner {
                    Again => held.tries += 1,
                    Last => held.tries = attempts - 1,
                    _ => {}
                }
                held
            });
            let mut result = match &held {
                Some(held) => self.work(held, push).await,
                None if matches!(inner, HandOver) => self.hand_over().await,
                None => panic!("{}: no job for step {number}", situation.name),
            };
            names.done();
            if held.is_some() {
                last = held;
            }
            self.queue_takes(true).await;
            names.replace(&mut result);
            lines.push(format!("{} returns {result}", step.text()));
            let (asked, wrong) = {
                let mut running = self.service.running.lock().unwrap();
                let running = running.as_mut().unwrap();
                let (asked, wrong) = (&mut running.asked, &mut running.wrong);
                (std::mem::take(asked), std::mem::take(wrong))
            };
            for mut ask in asked {
                names.replace(&mut ask);
                lines.push(format!("  {ask}"));
            }
            let outside = std::mem::take(&mut *self.outside.lock().unwrap());
            lines.extend(
                [wrong, outside]
                    .concat()
                    .iter()
                    .map(|text| format!("  {text}")),
            );
            // The rows get their names first, and the jobs that tell of them use these.
            let new = read(&self.owner).await;
            let changed = changes(&old, &new, &mut names);
            for queue in [&*self.queue, &self.push] {
                let mut added = queue.get_jobs(&[], 0, -1, true).await.unwrap();
                added.sort_by_key(|job| job.timestamp());
                let ours = added.iter().filter(|job| {
                    job.name().ends_with("-match") || job.name().ends_with("-import")
                });
                jobs.extend(ours.map(Held::of));
                let mut shown = added.iter().map(|job| names.job(job)).collect::<Vec<_>>();
                queue.obliterate(true, 1000).await.unwrap();
                names.sort(&mut shown);
                for mut job in shown {
                    names.replace(&mut job);
                    lines.push(format!("  queued {job}"));
                }
            }
            lines.extend(changed);
        }
        lines.push(String::new());
        lines
    }
}

// A process has one stand-in, so each of these needs its own.

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn reading_imports_ask_and_leave_the_same() {
    if settings::hardcover_catalog().is_none() {
        let without = include_str!("import_jobs/reading_not_set_up.txt");
        return compare("reading_not_set_up", reading::NOT_SET_UP, without).await;
    }
    let expected = include_str!("import_jobs/reading.txt");
    compare("reading", reading::SITUATIONS, expected).await;
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn film_imports_ask_and_leave_the_same() {
    if settings::tmdb().is_none() {
        let without = include_str!("import_jobs/films_not_set_up.txt");
        return compare("films_not_set_up", films::NOT_SET_UP, without).await;
    }
    let expected = include_str!("import_jobs/films.txt");
    compare("films", films::SITUATIONS, expected).await;
}

async fn compare(file: &str, situations: &[Situation], expected: &str) {
    let connect = async |name: &str| {
        let options = PgPoolOptions::new().max_connections(4);
        options.connect(&env::var(name).unwrap()).await.unwrap()
    };
    let owner = connect("JOBS_OWNER_URL").await;
    let worker = connect("JOBS_WORKER_URL").await;
    let redis = RedisConnectionOptions::new().url(env::var("REDIS_URL").unwrap());
    let queue = async |name| schedules::connect(name, &redis).await.unwrap();
    let (queue, push) = (
        Arc::new(queue(schedules::PRIMARY).await),
        queue("kamille-push").await,
    );
    let refuse = include_str!("import_jobs/refuse.sql");
    sqlx::raw_sql(refuse).execute(&owner).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    outside::stand_in_at(listener.local_addr().unwrap());
    let outside = consumers::trap().await;
    clock::skip_pauses(true);
    let service = Service {
        running: Arc::default(),
        owner: owner.clone(),
        documents: Arc::default(),
        pairs: watch::Sender::default(),
    };
    let app = Router::new().fallback(stand_in).with_state(service.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let stage = Stage {
        owner,
        worker,
        queue,
        push,
        service,
        outside,
    };
    let mut lines = vec![];
    for situation in situations {
        lines.extend(stage.play(situation).await);
    }
    let mut found = lines.join("\n");
    for text in stage.service.documents.lock().unwrap().values() {
        write!(found, "\n{text}").unwrap();
    }
    // Behind a transaction pooler the next statement may come to another connection.
    if env::var("DATABASE_PREPARED_STATEMENTS").as_deref() == Ok("off") {
        let kept = sqlx::raw_sql("SELECT statement FROM pg_prepared_statements");
        let kept = kept.fetch_all(&stage.worker).await.unwrap();
        let kept: Vec<String> = kept.iter().map(|row| row.get(0)).collect();
        assert!(kept.is_empty(), "these stay prepared: {kept:#?}");
    }
    stage.queue.close().await;
    stage.push.close().await;
    server.abort();
    if found != expected {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/tmp");
        std::fs::create_dir_all(folder).unwrap();
        let path = format!("{folder}/import_jobs_{file}.txt");
        std::fs::write(&path, &found).unwrap();
        panic!(
            "The jobs ask or leave something else. Compare {path} with src/jobs/import_jobs/{file}.txt:\n{}",
            stored::difference(expected, &found)
        );
    }
}
