//! What the jobs of Hevy and Strava ask the services and what they leave in the database, for
//! one situation after another. `fitness_jobs/*.txt` hold it, a line for each request, each
//! queued job and each row that came, changed or went, so a move of the code shows any
//! difference. `scripts/queue-maintenance.sh` prepares the database.
mod hevy_accounts;
mod hevy_export;
mod hevy_import;
mod names;
mod strava_accounts;
mod strava_details;
mod strava_sync;

use super::{consumers, effects, exercise_link, hevy, schedules, strava};
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use bullmq::{Queue, options::RedisConnectionOptions};
use kamille_platform::{cover_store::Covers, integration_key::Key, outside, settings, stored};
use names::{Clock, Names};
use serde_json::{Map, Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{
    collections::{BTreeMap, HashMap},
    env,
    sync::{Arc, Mutex},
    time::Duration,
};
use uuid::Uuid;

/// Everything that the jobs read or write, parents first.
const TABLES: [&str; 27] = [
    "integration_accounts",
    "integration_credentials",
    "integration_sync_state",
    "integration_sync_runs",
    "kamille_api_sync_jobs",
    "kamille_api_provider_jobs",
    "exercises",
    "activities",
    "activity_sets",
    "hevy_workout_exports",
    "hevy_exercise_links",
    "fitness_routine_folders",
    "fitness_routines",
    "fitness_routine_items",
    "fitness_routine_sets",
    "fitness_progress_entries",
    "fitness_progress_measurements",
    "storage_files",
    "storage_file_variants",
    "storage_erasures",
    "strava_activities",
    "strava_activity_photos",
    "strava_activity_comments",
    "strava_activity_kudos",
    "kamille_api_fitness_effects",
    "notifications",
    "app_problems",
];
/// The fields that name a row of a table without an id.
const KEYS: [&str; 4] = ["account_id", "user_id", "activity_id", "exercise_id"];

#[derive(Clone, Copy, Debug)]
enum Job {
    HevyPoll,
    /// A sync that the person asked for.
    HevyRequest,
    /// Connect an account with the key that stands in the place of the SQL.
    HevyAccount,
    /// The job of the queue, with its data.
    HevyExport(&'static str),
    /// Hand the workouts that Kamille saved over to the queue.
    Dispatch,
    ExerciseLinks,
    StravaPoll,
    StravaRequest,
    StravaAccount,
    /// The person wants one workout read anew.
    StravaRefresh,
}
impl Job {
    fn account(self) -> Option<&'static str> {
        match self {
            Job::HevyAccount => Some("hevy"),
            Job::StravaAccount => Some("strava"),
            _ => None,
        }
    }
}

/// One request, as the stand-in for the services sees it.
struct Ask<'a> {
    /// The method and the address without the version, as in `GET athlete/activities`.
    what: &'a str,
    query: &'a BTreeMap<String, String>,
    body: &'a Value,
    token: &'a str,
    /// Which job of the situation asks, from 0.
    job: usize,
    /// How often this job has asked for exactly this before.
    before: usize,
    clock: &'a Clock,
}
impl Ask<'_> {
    fn page(&self) -> &str {
        self.query.get("page").map_or("", String::as_str)
    }
    /// A time so far from the start, such as `-3d`.
    fn at(&self, distance: &str) -> String {
        self.clock.at(distance)
    }
}

enum Reply {
    Data(Value),
    Status(u16),
    Refused(u16, Value),
    Broken,
    /// Nothing until the job gives up.
    Slow,
    /// An answer that sends the job somewhere else.
    Moved(&'static str),
    /// Something that happens in the database before this answer comes.
    Meanwhile(&'static str, Value),
    /// How many requests Strava has counted in a quarter of an hour and in a day.
    Used(&'static str, Box<Reply>),
}
use Job::{
    Dispatch, ExerciseLinks, HevyAccount, HevyExport, HevyPoll, HevyRequest, StravaAccount,
    StravaPoll, StravaRefresh, StravaRequest,
};
use Reply::{Broken, Data, Meanwhile, Moved, Refused, Slow, Status, Used};

struct Situation {
    name: &'static str,
    /// Changes the accounts before the first job.
    setup: &'static str,
    /// Each job with SQL that runs before it.
    jobs: &'static [(Job, &'static str)],
    answer: fn(&Ask) -> Option<Reply>,
}

/// What the stand-in knows while a job runs.
struct Running {
    clock: Clock,
    answer: fn(&Ask) -> Option<Reply>,
    job: usize,
    asked: Vec<Value>,
    before: HashMap<String, usize>,
    unexpected: Vec<String>,
}
type Shared = Arc<Mutex<Option<Running>>>;
/// The jobs that run, and the database for what happens meanwhile.
type Service = (Shared, PgPool);

async fn stand_in(State((running, owner)): State<Service>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.unwrap();
    let header = |name: &str| parts.headers.get(name).map(|v| v.to_str().unwrap());
    let form = header("content-type").is_some_and(|v| v.ends_with("form-urlencoded"));
    let body = if form {
        let fields = url::form_urlencoded::parse(&bytes).into_owned();
        json!(fields.collect::<BTreeMap<String, String>>())
    } else {
        serde_json::from_slice(&bytes).unwrap_or_default()
    };
    let address = parts.uri.path().trim_start_matches('/');
    let query = url::form_urlencoded::parse(parts.uri.query().unwrap_or_default().as_bytes());
    let query: BTreeMap<String, String> = query.into_owned().collect();
    let token = header("api-key").or(header("authorization"));
    let mut asked = json!({"request":format!("{} {address}", parts.method)});
    if !query.is_empty() {
        asked["query"] = json!(query);
    }
    if let Some(token) = token {
        asked["token"] = json!(token);
    }
    if !bytes.is_empty() {
        asked["body"] = body.clone();
    }
    let path = [
        "api.hevyapp.com/v1/",
        "www.strava.com/api/v3/",
        "www.strava.com/",
    ];
    let path = path.iter().find_map(|base| address.strip_prefix(base));
    let what = format!("{} {}", parts.method, path.unwrap_or(address));
    let (reply, filled) = {
        let mut running = running.lock().unwrap();
        let running = running.as_mut().unwrap();
        running.asked.push(asked);
        let before = running
            .before
            .entry(format!("{what} {query:?}"))
            .or_default();
        let ask = Ask {
            what: &what,
            query: &query,
            body: &body,
            token: token.unwrap_or_default(),
            job: running.job,
            before: *before,
            clock: &running.clock,
        };
        *before += 1;
        let reply = (running.answer)(&ask).unwrap_or_else(|| {
            running.unexpected.push(format!("{what} {query:?}"));
            Status(501)
        });
        let sql = match &reply {
            Meanwhile(sql, _) => running.clock.fill(sql),
            _ => String::new(),
        };
        (reply, sql)
    };
    if !filled.is_empty() {
        sqlx::raw_sql(&filled).execute(&owner).await.unwrap();
    }
    send(reply).await
}
async fn send(reply: Reply) -> Response {
    let code = |code| StatusCode::from_u16(code).unwrap();
    // Strava says this with each answer. Hevy does not, and nobody reads it there.
    let counted = |used: &str| {
        let mut headers = HeaderMap::new();
        headers.insert("x-ratelimit-limit", "200,2000".parse().unwrap());
        headers.insert("x-ratelimit-usage", used.parse().unwrap());
        headers
    };
    let (used, reply) = match reply {
        Used(used, reply) => (used, *reply),
        reply => ("1,2", reply),
    };
    let response = match reply {
        Used(..) => unreachable!("counted once"),
        Data(data) | Meanwhile(_, data) => Json(data).into_response(),
        Status(status) => (code(status), "{}").into_response(),
        Refused(status, data) => (code(status), Json(data)).into_response(),
        Broken => "<html>".into_response(),
        Slow => {
            // Every job gives up before.
            tokio::time::sleep(Duration::from_secs(60)).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Moved(place) => (StatusCode::FOUND, [("location", place)]).into_response(),
    };
    (counted(used), response).into_response()
}

/// Gives every picture, except the one that is gone, and stores all but the broken one. Notes
/// what it was asked.
struct Pictures(Shared);
impl Pictures {
    fn note(&self, line: Value) {
        self.0.lock().unwrap().as_mut().unwrap().asked.push(line);
    }
}
impl Covers for Pictures {
    async fn cover(&self, url: &str) -> Option<(Value, Vec<u8>)> {
        self.note(json!({"picture":url}));
        let data = json!({"mime":"image/png","size":3,"bucket":"test","region":"here",
            "httpBase":"https://pictures.example.test/"});
        let bytes = if url.ends_with("broken") {
            vec![0]
        } else {
            vec![1, 2, 3]
        };
        (!url.ends_with("gone")).then_some((data, bytes))
    }
    async fn upload_cover(&self, key: &str, mime: &str, bytes: Vec<u8>) -> Option<Value> {
        self.note(json!({"stored":key,"type":mime,"bytes":&bytes}));
        // One size is too large to be right.
        let sizes = json!({"small":11,"medium":5_000_000});
        (bytes != [0]).then_some(sizes)
    }
}

fn key() -> Key {
    Key::load().unwrap()
}
/// The text instead of each cipher, because every run encrypts anew.
fn open(row: &mut Map<String, Value>) {
    for name in ["access_token", "refresh_token"] {
        let cipher = row.remove(&format!("{name}_enc"));
        let iv = row.remove(&format!("{name}_iv"));
        if let (Some(Value::String(cipher)), Some(Value::String(iv))) = (cipher, iv) {
            let text = key().open(&cipher, &iv);
            row.insert(name.into(), json!(text.as_deref().unwrap_or("unreadable")));
        }
    }
    // Only a ticket that nobody took still has these.
    for name in ["cipher", "nonce"] {
        if let Some(text @ Value::String(_)) = row.get_mut(name) {
            *text = "<sealed>".into();
        }
    }
}

type Rows = HashMap<&'static str, BTreeMap<String, Map<String, Value>>>;
async fn read(owner: &PgPool) -> Rows {
    let mut all = HashMap::new();
    for table in TABLES {
        // The exercises of the catalogue are the same for everyone, and are many.
        let only = if table == "exercises" {
            "WHERE user_id IS NOT NULL"
        } else {
            ""
        };
        let sql = format!("SELECT to_jsonb(t) FROM public.{table} t {only}");
        let found: Vec<Value> = sqlx::query_scalar(&sql).fetch_all(owner).await.unwrap();
        let mut rows = BTreeMap::new();
        for row in found {
            let Value::Object(mut row) = row else {
                unreachable!()
            };
            open(&mut row);
            // The start of the hour, at another distance in every run.
            row.remove("hour");
            row.retain(|_, value| !value.is_null());
            rows.insert(json!(named_by(&row)).to_string(), row);
        }
        all.insert(table, rows);
    }
    all
}
fn named_by(row: &Map<String, Value>) -> Map<String, Value> {
    let keys = if row.contains_key("id") {
        &["id"][..]
    } else {
        &KEYS
    };
    let fields = row.iter().filter(|(name, _)| keys.contains(&name.as_str()));
    fields.map(|(name, v)| (name.clone(), v.clone())).collect()
}
/// A new row is shown whole, and of one that changed what is different.
fn changes(old: &Rows, new: &Rows, names: &mut Names) -> Vec<String> {
    let mut lines = vec![];
    for table in TABLES {
        let (old, new) = (&old[table], &new[table]);
        let mut came = vec![];
        let mut changed = vec![];
        for (key, row) in new {
            let Some(before) = old.get(key) else {
                came.push(json!(row));
                continue;
            };
            if before == row {
                continue;
            }
            let mut fields = named_by(row);
            for (name, value) in row {
                if before.get(name) != Some(value) {
                    fields.insert(name.clone(), value.clone());
                }
            }
            for name in before.keys().filter(|name| !row.contains_key(*name)) {
                fields.insert(name.clone(), Value::Null);
            }
            changed.push(json!(fields));
        }
        let gone = old.iter().filter(|(key, _)| !new.contains_key(*key));
        let gone = gone.map(|(_, row)| json!(named_by(row))).collect();
        for (sign, mut rows) in [("-", gone), ("~", changed), ("+", came)] {
            names.sort(&mut rows);
            for row in &mut rows {
                names.replace(row);
                lines.push(format!("  {sign} {table} {row}"));
            }
        }
    }
    lines
}

/// A ticket of the website, as it asks the worker to connect or disconnect an account:
/// `link CODE`, `unlink`, `drain`, or nothing at all.
async fn ticket(owner: &PgPool, provider: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    let (operation, code) = text.split_once(' ').unwrap_or((text, ""));
    let id = Uuid::new_v4();
    let of = |right, wrong| if code == wrong { "other" } else { right };
    let packet = json!({"id":id,"user":of("me","of-someone-else"),
        "provider":of(provider,"of-another-service"),"operation":"link","data":{"code":code}});
    let sealed = (operation == "link").then(|| key().seal(&packet.to_string()).unwrap());
    let (cipher, nonce) = sealed.unzip();
    let age = if code == "too-old" { 30. } else { 0. };
    sqlx::query(
        "INSERT INTO kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce,created_at)
         VALUES($1,'me',$2,$3,$4,$5,now()-make_interval(secs=>$6))",
    )
    .bind(id)
    .bind(provider)
    .bind(operation)
    .bind(cipher)
    .bind(nonce)
    .bind(age)
    .execute(owner)
    .await
    .unwrap();
}

struct Stage {
    owner: PgPool,
    worker: PgPool,
    /// Every queue that may get a job, so that the stored text does not depend on which one.
    queues: Vec<Arc<Queue>>,
    running: Shared,
    /// The requests that were not for the stand-in.
    outside: Arc<Mutex<Vec<String>>>,
}
impl Stage {
    async fn run(&self, job: Job) -> Value {
        let (db, queue) = (&self.worker, &self.queues[0]);
        let pictures = Pictures(self.running.clone());
        let word = |result: Result<Value, ()>| result.unwrap_or(json!("failed"));
        match job {
            Job::HevyPoll => word(hevy::import::poll(db).await),
            Job::HevyRequest => word(hevy::import::drain(db).await.map(Value::from)),
            Job::HevyAccount => word(hevy::connection::drain(db).await.map(Value::from)),
            Job::HevyExport(data) => {
                let data = self
                    .running
                    .lock()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .clock
                    .fill(data);
                let data = serde_json::from_str(&data).unwrap();
                match hevy::run(db, queue, &data).await {
                    Ok(value) => value,
                    Err(bullmq::Error::Unrecoverable(text)) => json!({"failed":text}),
                    Err(error) => panic!("{error}"),
                }
            }
            Job::Dispatch => {
                let pump = effects::Pump::dispatch(db.clone(), queue.clone(), queue.clone());
                // Each batch has four of them, so the first look that finds nothing ends it.
                let due = "SELECT count(*) FROM kamille_api_fitness_effects j JOIN hevy_workout_exports h USING(activity_id)
                    WHERE j.action='hevy' AND j.status<>'done' AND h.status='pending'";
                let emptied = async {
                    let due = async || {
                        sqlx::query_scalar::<_, i64>(due)
                            .fetch_one(&self.owner)
                            .await
                    };
                    while due().await.unwrap() > 0 {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                };
                let done = tokio::time::timeout(Duration::from_secs(30), emptied).await;
                done.expect("the saved workouts stay where they are");
                pump.stop().await;
                Value::Null
            }
            Job::ExerciseLinks => match exercise_link::drain(db).await {
                Ok(found) => json!(found),
                Err(_) => json!("failed"),
            },
            Job::StravaPoll => word(strava::poll(db, &pictures).await),
            Job::StravaRequest => word(strava::drain(db, &pictures).await.map(Value::from)),
            Job::StravaAccount => word(strava::connection::drain(db).await.map(Value::from)),
            Job::StravaRefresh => word(strava::refresh(db, &pictures).await.map(Value::from)),
        }
    }

    fn begin(&self, clock: &Clock, answer: fn(&Ask) -> Option<Reply>) {
        *self.running.lock().unwrap() = Some(Running {
            clock: clock.clone(),
            answer,
            job: 0,
            asked: vec![],
            before: HashMap::new(),
            unexpected: vec![],
        });
    }

    /// The process counts the requests to Strava for all accounts, in a quarter of an hour and
    /// in a day. So a situation begins with a request after which nearly nothing is used, and is
    /// played again when one of the two ended meanwhile.
    async fn play(&self, situation: &Situation) -> Vec<String> {
        loop {
            let clock = Clock::now();
            self.prepare(&clock).await;
            self.begin(&clock, |_| Some(Data(json!([]))));
            strava::poll(&self.worker, &Pictures(self.running.clone()))
                .await
                .unwrap();
            let clock = Clock::now();
            self.prepare(&clock).await;
            self.begin(&clock, situation.answer);
            let lines = self.situation(situation, &clock).await;
            if clock.same_quarter() {
                return lines;
            }
        }
    }

    async fn situation(&self, situation: &Situation, clock: &Clock) -> Vec<String> {
        let owner = &self.owner;
        let sql = async |sql: &str| {
            sqlx::raw_sql(&clock.fill(sql))
                .execute(owner)
                .await
                .unwrap();
        };
        let mut names = Names::new(clock);
        sql(situation.setup).await;
        let mut lines = vec![format!("# {}", situation.name)];
        let mut last = read(owner).await;
        for (number, (job, before)) in situation.jobs.iter().enumerate() {
            names.step();
            match job.account() {
                Some(provider) => ticket(owner, provider, before).await,
                None => sql(before).await,
            }
            // What was there before belongs to the setup and not to the job. A ticket is new.
            if job.account().is_none() {
                last = read(owner).await;
            }
            self.running.lock().unwrap().as_mut().unwrap().job = number;
            let mut result = self.run(*job).await;
            let (asked, unexpected) = {
                let mut running = self.running.lock().unwrap();
                let running = running.as_mut().unwrap();
                running.before.clear();
                (
                    std::mem::take(&mut running.asked),
                    std::mem::take(&mut running.unexpected),
                )
            };
            assert_eq!(unexpected, Vec::<String>::new(), "{}", situation.name);
            let outside = std::mem::take(&mut *self.outside.lock().unwrap());
            assert_eq!(outside, Vec::<String>::new(), "{}", situation.name);
            names.done(&asked);
            names.replace(&mut result);
            let job = match job {
                Job::HevyExport(data) => format!("HevyExport {data}"),
                job => format!("{job:?}"),
            };
            lines.push(format!("{job} returns {result}"));
            let mut same = 1;
            for (place, ask) in asked.iter().enumerate() {
                if asked.get(place + 1) == Some(ask) {
                    same += 1;
                    continue;
                }
                let mut ask = ask.clone();
                names.replace(&mut ask);
                lines.push(match same {
                    1 => format!("  {ask}"),
                    _ => format!("  {same} times {ask}"),
                });
                same = 1;
            }
            let mut waiting = vec![];
            for queue in &self.queues {
                for job in queue.get_jobs(&[], 0, -1, true).await.unwrap() {
                    let options = job.opts();
                    waiting.push(json!({"name":job.name(),"data":job.data(),
                        "delay":format!("{} ms", job.delay()),"attempts":options.attempts,
                        "backoff":options.backoff,"once":options.deduplication,
                        "keep":[options.remove_on_complete,options.remove_on_fail]}));
                }
                queue.obliterate(true, 1000).await.unwrap();
            }
            names.sort(&mut waiting);
            for job in &mut waiting {
                names.replace(job);
                lines.push(format!("  queued {job}"));
            }
            let now = read(owner).await;
            lines.extend(changes(&last, &now, &mut names));
            last = now;
        }
        lines.push(String::new());
        lines
    }

    /// Two people with an account at Hevy and one at Strava each. The jobs may only use those of
    /// the second one where a situation connects them.
    async fn prepare(&self, clock: &Clock) {
        let owner = &self.owner;
        sqlx::raw_sql(
            "DELETE FROM kamille_api_provider_jobs; DELETE FROM app_problems; DELETE FROM storage_erasures;
             DELETE FROM strava_activity_photos; DELETE FROM storage_files;
             DELETE FROM public.\"user\" WHERE id IN ('me','other')",
        )
        .execute(owner)
        .await
        .unwrap();
        let accounts = clock.fill(include_str!("fitness_jobs/accounts.sql"));
        sqlx::raw_sql(&accounts).execute(owner).await.unwrap();
        for (user, access, refresh) in [
            ("me", "first", "first-refresh"),
            ("other", "other", "other-refresh"),
        ] {
            let ((access, iv), (refresh, nonce)) =
                (key().seal(access).unwrap(), key().seal(refresh).unwrap());
            sqlx::query(
                "UPDATE integration_credentials c SET access_token_enc=$2,access_token_iv=$3,
                   refresh_token_enc=CASE kind WHEN 'oauth' THEN $4 END,refresh_token_iv=CASE kind WHEN 'oauth' THEN $5 END
                 FROM integration_accounts a WHERE a.id=c.account_id AND a.user_id=$1",
            )
            .bind(user)
            .bind(access)
            .bind(iv)
            .bind(refresh)
            .bind(nonce)
            .execute(owner)
            .await
            .unwrap();
        }
    }
}

type File = (&'static str, &'static [Situation], &'static str);

// A process has one stand-in, so each of these needs its own.

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn hevy_asks_and_leaves_the_same() {
    compare(&[
        (
            "hevy_import",
            hevy_import::SITUATIONS,
            include_str!("fitness_jobs/hevy_import.txt"),
        ),
        (
            "hevy_export",
            hevy_export::SITUATIONS,
            include_str!("fitness_jobs/hevy_export.txt"),
        ),
        (
            "hevy_accounts",
            hevy_accounts::SITUATIONS,
            include_str!("fitness_jobs/hevy_accounts.txt"),
        ),
    ])
    .await;
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn strava_asks_and_leaves_the_same() {
    if settings::credentials("strava").is_none() {
        let without = include_str!("fitness_jobs/strava_not_set_up.txt");
        return compare(&[("strava_not_set_up", strava_accounts::NOT_SET_UP, without)]).await;
    }
    compare(&[
        (
            "strava_sync",
            strava_sync::SITUATIONS,
            include_str!("fitness_jobs/strava_sync.txt"),
        ),
        (
            "strava_details",
            strava_details::SITUATIONS,
            include_str!("fitness_jobs/strava_details.txt"),
        ),
        (
            "strava_accounts",
            strava_accounts::SITUATIONS,
            include_str!("fitness_jobs/strava_accounts.txt"),
        ),
    ])
    .await;
}

async fn compare(files: &[File]) {
    let connect = async |name: &str| {
        let options = PgPoolOptions::new().max_connections(4);
        options.connect(&env::var(name).unwrap()).await.unwrap()
    };
    let owner = connect("JOBS_OWNER_URL").await;
    let worker = connect("JOBS_WORKER_URL").await;
    let redis = RedisConnectionOptions::new().url(env::var("REDIS_URL").unwrap());
    let mut queues = vec![];
    for name in ["kamille", schedules::MAINTENANCE] {
        queues.push(Arc::new(schedules::connect(name, &redis).await.unwrap()));
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    outside::stand_in_at(listener.local_addr().unwrap());
    let outside = consumers::trap().await;
    let running = Shared::default();
    let app = Router::new().fallback(stand_in);
    let app = app.with_state((running.clone(), owner.clone()));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let stage = Stage {
        owner,
        worker,
        queues,
        running,
        outside,
    };
    let only = env::var("JOBS_ONLY").unwrap_or_default();
    let mut different = vec![];
    for (file, situations, expected) in files {
        if !only.is_empty() && only != *file {
            continue;
        }
        let mut lines = vec![];
        for situation in *situations {
            lines.extend(stage.play(situation).await);
        }
        let found = lines.join("\n");
        if found != *expected {
            let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/tmp");
            std::fs::create_dir_all(folder).unwrap();
            let path = format!("{folder}/fitness_jobs_{file}.txt");
            std::fs::write(&path, &found).unwrap();
            different.push(format!(
                "{path} with src/jobs/fitness_jobs/{file}.txt:\n{}",
                stored::difference(expected, &found)
            ));
        }
    }
    for queue in &stage.queues {
        queue.close().await;
    }
    server.abort();
    assert!(
        different.is_empty(),
        "The jobs ask or leave something else. Compare {}",
        different.join("\nand ")
    );
}
