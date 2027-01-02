//! What the jobs of tasks, Todoist and GitHub ask the services and what they leave in the
//! database, for one situation after another. `productivity_jobs/*.txt` hold it, a line
//! for each request, each queued job and each row that changed, so a move of the code
//! shows any difference. `scripts/queue-maintenance.sh` prepares the database.
mod connections;
mod github;
mod names;
mod todoist;
mod todoist_old;
mod todoist_problems;
mod todoist_push;

use super::{
    effects, github as github_jobs, library_connection, productivity_queue as queue_jobs,
    schedules, todoist as todoist_jobs,
};
use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use bullmq::{
    Queue,
    options::{JobOptions, RedisConnectionOptions},
};
use chrono::{DateTime, Utc};
use kamille_platform::integration_key::Key;
use names::{Clock, Names};
use serde_json::{Map, Value, json};
use sqlx::{ConnectOptions, Connection, PgConnection, PgPool, postgres::PgPoolOptions};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

/// Everything that the jobs read or write, parents first.
const TABLES: [&str; 24] = [
    "integration_accounts",
    "integration_credentials",
    "integration_sync_state",
    "integration_sync_runs",
    "kamille_api_sync_jobs",
    "kamille_api_effects",
    "kamille_api_provider_jobs",
    "task_projects",
    "task_sections",
    "task_labels",
    "task_filters",
    "tasks",
    "task_completions",
    "task_view_options",
    "task_changes",
    "todoist_links",
    "todoist_comments",
    "todoist_productivity",
    "todoist_karma_days",
    "github_repositories",
    "github_pull_requests",
    "github_activity",
    "notifications",
    "app_problems",
];

#[derive(Clone, Copy, Debug)]
enum Job {
    TodoistPoll,
    /// A sync that the person asked for.
    TodoistManual,
    /// The job of the queue, with its data. `me` is the account.
    TodoistQueued(&'static str),
    /// The same, when it waited in the queue for a minute.
    TodoistLate(&'static str),
    GithubPoll,
    GithubManual,
    GithubQueued(&'static str),
    /// Connect or disconnect GitHub.
    GithubAccount,
    /// Connect or disconnect Todoist.
    TodoistAccount,
    /// Hand the noted changes over to the queue.
    Dispatch,
    /// No job. From here on the queue `is full`, so that nobody can open it, or it can be opened
    /// and `takes no job`, or none of GitHub for `me` or `other`, or it `works`.
    Queue(&'static str),
}

/// One request, as the stand-in for the services sees it.
struct Ask<'a> {
    /// Without the scheme, as in `api.todoist.com/api/v1/sync`.
    place: &'a str,
    /// The fields of a form, or a JSON body.
    body: &'a Value,
    /// Which job of the situation asks, from 0.
    job: usize,
    /// How often this job has asked the same place for the same thing before.
    before: usize,
    clock: &'a Clock,
}
impl Ask<'_> {
    /// What it asks for, where one place answers several questions.
    fn what(&self) -> &str {
        what(self.place, self.body)
    }
}
fn what<'a>(place: &'a str, body: &'a Value) -> &'a str {
    if let Some(query) = body["query"].as_str() {
        return query.split([' ', '(']).nth(1).unwrap();
    }
    match place {
        "api.todoist.com/api/v1/sync" if body["commands"].is_string() => "commands",
        "api.todoist.com/api/v1/sync" if body["resource_types"] == r#"["user"]"# => "user",
        "api.todoist.com/api/v1/sync" => "read",
        "api.todoist.com/api/v1/tasks/completed/stats" => "stats",
        "api.todoist.com/oauth/access_token" | "github.com/login/oauth/access_token" => "token",
        place => place,
    }
}

enum Reply {
    Data(Value),
    Status(u16),
    Refused(u16, Value),
    /// A refusal with these headers.
    Wait(u16, Vec<(&'static str, String)>),
    Broken,
    /// An answer that comes later than a job waits.
    Slow,
    /// An answer that sends the job somewhere else.
    Moved(&'static str),
    /// Something that happens in the database before this answer comes.
    Meanwhile(String, Value),
    /// Another process works on the account until then, and does this meanwhile.
    Beside(&'static str, Until, &'static str, Box<Reply>),
}
/// When another process is done with an account.
#[derive(Clone, Copy)]
enum Until {
    Seconds(u64),
    /// So many steps of the job have waited for it in vain, and one more waits. So it does not
    /// matter how fast the machine is.
    Failed(usize),
}
use Reply::{Beside, Broken, Data, Meanwhile, Moved, Refused, Slow, Status, Wait};

struct Situation {
    name: &'static str,
    /// Changes the accounts before the first job.
    setup: &'static str,
    /// Each job with SQL that runs before it.
    jobs: &'static [(Job, &'static str)],
    answer: fn(&Ask) -> Option<Reply>,
}

/// The same answer of Todoist or GitHub for every command that it gets.
fn accepted(ask: &Ask) -> Value {
    statuses(ask, |_| json!("ok"))
}
/// What Todoist says to each command, and the new id of what it created.
fn statuses(ask: &Ask, status: impl Fn(&Value) -> Value) -> Value {
    let commands: Vec<Value> =
        serde_json::from_str(ask.body["commands"].as_str().unwrap()).unwrap();
    let mut answer = json!({"sync_status":{},"temp_id_mapping":{}});
    for command in &commands {
        let status = status(command);
        if status == "ok"
            && let Some(temporary) = command["temp_id"].as_str()
        {
            let args = &command["args"];
            let name = args["name"].as_str().or(args["content"].as_str()).unwrap();
            let id = format!("new-{}", name.to_lowercase().replace(' ', "-"));
            answer["temp_id_mapping"][temporary] = json!(id);
        }
        answer["sync_status"][command["uuid"].as_str().unwrap()] = status;
    }
    answer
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
/// The jobs that run, and the database for what happens meanwhile.
type Service = (Arc<Mutex<Option<Running>>>, PgPool);

/// A list that would only repeat itself is counted.
const LONG: usize = 40;

async fn stand_in(State((service, owner)): State<Service>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.unwrap();
    let header = |name: header::HeaderName| {
        let value = parts.headers.get(name)?;
        Some(value.to_str().unwrap().to_owned())
    };
    let form = header(header::CONTENT_TYPE).is_some_and(|v| v.ends_with("form-urlencoded"));
    let body = if form {
        let fields = url::form_urlencoded::parse(&bytes).into_owned();
        json!(fields.collect::<BTreeMap<String, String>>())
    } else {
        serde_json::from_slice(&bytes).unwrap_or_default()
    };
    let place = parts.uri.path().trim_start_matches('/').to_owned();
    let address = parts.uri.to_string();
    let mut shown = body.clone();
    for name in ["commands", "resource_types"] {
        if let Some(text) = body[name].as_str() {
            shown[name] = serde_json::from_str(text).unwrap();
        }
    }
    // Views come from the database in no order, and need none.
    if let Some(commands) = shown.get_mut("commands").and_then(Value::as_array_mut)
        && commands.iter().all(|c| c["type"] == "view_options_set")
    {
        commands.sort_by_cached_key(|command| command["args"].to_string());
    }
    if let Some(commands) = shown["commands"].as_array().filter(|c| c.len() > LONG) {
        let mut kinds = BTreeMap::<_, usize>::new();
        for command in commands {
            *kinds.entry(command["type"].as_str().unwrap()).or_default() += 1;
        }
        shown["commands"] = json!(kinds);
    }
    let mut asked = json!({"request":format!("{} {}", parts.method, &address[1..])});
    let allowed = header(header::AUTHORIZATION).map(|value| match value.strip_prefix("Basic ") {
        Some(pair) => format!(
            "Basic {}",
            String::from_utf8(STANDARD.decode(pair).unwrap()).unwrap()
        ),
        None => value,
    });
    if let Some(allowed) = allowed {
        asked["authorization"] = json!(allowed);
    }
    // The headers that tell GitHub which answer to give.
    for name in ["accept", "x-github-api-version"] {
        let value = parts.headers.get(name).and_then(|v| v.to_str().ok());
        if let Some(value) = value.filter(|v| *v != "*/*") {
            asked[name] = json!(value);
        }
    }
    let reply = {
        let mut running = service.lock().unwrap();
        let running = running.as_mut().unwrap();
        let what = what(&place, &body).to_owned();
        let first = !running.before.contains_key(&format!("query {what}"));
        if let Some(query) = body["query"].as_str() {
            // Whole once for each situation that sends it.
            shown["query"] = if first {
                running.before.insert(format!("query {what}"), 1);
                json!(query.split_whitespace().collect::<Vec<_>>().join(" "))
            } else {
                json!(what)
            };
        }
        if !shown.is_null() {
            asked["body"] = shown;
        }
        running.asked.push(asked);
        let key = format!("{} {what}", running.job);
        let before = running.before.entry(key).or_default();
        let ask = Ask {
            place: &place,
            body: &body,
            job: running.job,
            before: *before,
            clock: &running.clock,
        };
        *before += 1;
        let reply = (running.answer)(&ask).unwrap_or_else(|| {
            running.unexpected.push(format!("{address} {what}"));
            Status(501)
        });
        match reply {
            Meanwhile(sql, data) => Meanwhile(running.clock.fill(&sql), data),
            reply => reply,
        }
    };
    let reply = match reply {
        Beside(account, until, sql, reply) => {
            let clock = Clock::now();
            let lock = format!("SELECT FROM integration_accounts WHERE id='{account}' FOR UPDATE");
            let mut other = hold(&owner, &clock.fill(&lock)).await;
            if !sql.is_empty() {
                let sql = clock.fill(sql);
                sqlx::query(&sql).execute(&mut other).await.unwrap();
            }
            tokio::spawn(async move {
                match until {
                    Until::Seconds(seconds) => {
                        tokio::time::sleep(Duration::from_secs(seconds)).await;
                    }
                    Until::Failed(steps) => waited(&mut other, steps + 1).await,
                }
                sqlx::query("COMMIT").execute(&mut other).await.unwrap();
                other.close().await.unwrap();
            });
            *reply
        }
        reply => reply,
    };
    match reply {
        Beside(..) => unreachable!("one process at a time"),
        Data(data) => Json(data).into_response(),
        Status(code) => (StatusCode::from_u16(code).unwrap(), "{}").into_response(),
        Refused(code, data) => (StatusCode::from_u16(code).unwrap(), Json(data)).into_response(),
        Wait(code, headers) => {
            let mut reply = Response::new(Body::from("{}"));
            *reply.status_mut() = StatusCode::from_u16(code).unwrap();
            for (name, value) in headers {
                reply.headers_mut().insert(name, value.parse().unwrap());
            }
            reply
        }
        Broken => "<html>".into_response(),
        Slow => {
            // Every job gives up after 15 seconds.
            tokio::time::sleep(Duration::from_secs(40)).await;
            Json(json!({})).into_response()
        }
        Moved(place) => (StatusCode::FOUND, [("location", place)]).into_response(),
        Meanwhile(sql, data) => {
            sqlx::raw_sql(&sql).execute(&owner).await.unwrap();
            Json(data).into_response()
        }
    }
}

fn key() -> Key {
    Key::load().unwrap()
}
/// The text instead of each cipher, because every run encrypts anew.
fn open(row: &mut Map<String, Value>) {
    for name in ["access_token", "refresh_token"] {
        let (cipher, iv) = (format!("{name}_enc"), format!("{name}_iv"));
        let (Some(cipher), Some(iv)) = (row.remove(&cipher), row.remove(&iv)) else {
            continue;
        };
        if let (Some(cipher), Some(iv)) = (cipher.as_str(), iv.as_str()) {
            row.insert(name.into(), json!(key().open(cipher, iv).unwrap()));
        }
    }
}

/// The rows that are not as they were after the last job. A row that changed is shown
/// whole, and one that is gone by what names it.
async fn rows(
    owner: &PgPool,
    names: &mut Names,
    last: &mut HashMap<&'static str, BTreeMap<String, Value>>,
) -> Vec<String> {
    let mut lines = vec![];
    for table in TABLES {
        let sql = format!("SELECT to_jsonb(t) FROM public.{table} t");
        let found: Vec<Value> = sqlx::query_scalar(&sql).fetch_all(owner).await.unwrap();
        let old = last.remove(table).unwrap_or_default();
        let mut new = BTreeMap::new();
        for mut row in found {
            let fields = row.as_object_mut().unwrap();
            open(fields);
            // The start of the hour, at another distance in every run.
            fields.remove("hour");
            fields.retain(|_, value| !value.is_null());
            // Without the counts that are zero, so that a new count changes only the runs
            // that have it.
            if let Some(changes) = fields
                .get_mut("summary")
                .and_then(|summary| summary.get_mut("changes"))
                .and_then(Value::as_array_mut)
            {
                for change in &mut *changes {
                    let counts = change.as_object_mut().unwrap();
                    counts.retain(|_, count| *count != 0);
                }
                changes.retain(|change| change.as_object().unwrap().len() > 1);
            }
            let key = ["id", "account_id", "user_id", "action", "day"]
                .map(|name| fields.get(name).map(Value::to_string).unwrap_or_default());
            let end = if fields.contains_key("id") { 1 } else { 5 };
            new.insert(key[..end].join(" "), row);
        }
        let mut changed: Vec<Value> = new
            .iter()
            .filter(|(key, row)| old.get(*key) != Some(row))
            .map(|(_, row)| row.clone())
            .collect();
        names.sort(&mut changed);
        for row in &mut changed {
            names.replace(row);
            lines.push(format!("  {table} {row}"));
        }
        let mut gone: Vec<Value> = old
            .iter()
            .filter(|(key, _)| !new.contains_key(*key))
            .map(|(_, row)| {
                let mut short = json!({});
                for name in [
                    "id",
                    "user_id",
                    "name",
                    "content",
                    "kind",
                    "remote_id",
                    "local_id",
                    "status",
                    "reason",
                    "action",
                    "external_id",
                    "provider",
                    "access_token",
                    "dedupe_key",
                ] {
                    if !row[name].is_null() {
                        short[name] = row[name].clone();
                    }
                }
                short
            })
            .collect();
        names.sort(&mut gone);
        for row in &mut gone {
            names.replace(row);
            lines.push(format!("  {table} without {row}"));
        }
        last.insert(table, new);
    }
    if lines.len() > 4 * LONG {
        let mut counts = BTreeMap::<_, usize>::new();
        for line in &lines {
            *counts.entry(line.split(' ').nth(2).unwrap()).or_default() += 1;
        }
        return vec![format!("  rows that changed {}", json!(counts))];
    }
    lines
}

/// The jobs that came to the queue or left it since the last look. They stay there until
/// the situation ends, so one that is already waiting can keep another one out.
async fn queued(
    queue: &Queue,
    names: &mut Names,
    last: &mut BTreeMap<String, Value>,
) -> Vec<String> {
    let mut now = BTreeMap::new();
    for job in queue.get_jobs(&[], 0, -1, true).await.unwrap() {
        let options = job.opts();
        // Exact where it is a constant, and otherwise to the minute.
        let delay = job.delay();
        let delay = if delay < 30_000 {
            format!("{delay} ms")
        } else {
            format!("{} min", (delay + 30_000) / 60_000)
        };
        let row = json!({
            "name":job.name(),"data":job.data(),"delay":delay,"attempts":options.attempts,
            "backoff":options.backoff,"keep":[options.remove_on_complete,options.remove_on_fail],
            "once":options.deduplication,
        });
        now.insert(job.id().to_owned(), row);
    }
    let mut lines = vec![];
    for (rows, other, word) in [(&*last, &now, "no longer queued"), (&now, &*last, "queued")] {
        let mut rows: Vec<Value> = rows
            .iter()
            .filter(|(id, _)| !other.contains_key(*id))
            .map(|(_, row)| row.clone())
            .collect();
        names.sort(&mut rows);
        for row in &mut rows {
            names.replace(row);
            lines.push(format!("  {word} {row}"));
        }
    }
    *last = now;
    lines
}

/// Returns when that many steps have waited for what this connection locks, one after the other.
/// A job that asks for less ends it after half a minute, and then the stored text shows that.
async fn waited(other: &mut PgConnection, steps: usize) {
    let sql = "SELECT waitstart::text FROM pg_locks WHERE NOT granted AND waitstart IS NOT NULL
        AND pg_backend_pid()=ANY(pg_blocking_pids(pid))";
    let mut seen = HashSet::new();
    for _ in 0..1500 {
        let waits: Vec<String> = sqlx::query_scalar(sql)
            .fetch_all(&mut *other)
            .await
            .unwrap();
        seen.extend(waits);
        if seen.len() >= steps {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Another process that keeps what this SQL locks, until its connection ends.
async fn hold(owner: &PgPool, sql: &str) -> PgConnection {
    let mut other = owner.connect_options().connect().await.unwrap();
    for sql in ["BEGIN", sql] {
        sqlx::query(sql).execute(&mut other).await.unwrap();
    }
    other
}

/// A ticket of the website, as it asks the worker to connect or disconnect an account:
/// `link CODE`, `unlink`, or nothing at all.
async fn ticket(owner: &PgPool, provider: &str, text: &str) {
    let (operation, code) = match text.split_once(' ') {
        Some((operation, code)) => (operation, code),
        None if text.is_empty() => return,
        None => (text, ""),
    };
    let id = uuid::Uuid::new_v4();
    let user = if code == "of-someone-else" {
        "other"
    } else {
        "me"
    };
    let packet =
        json!({"id":id,"user":user,"provider":provider,"operation":"link","data":{"code":code}});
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
    redis: RedisConnectionOptions,
    queue: Arc<Queue>,
    service: Service,
}
impl Stage {
    async fn run(&self, job: Job) -> Value {
        let (db, queue) = (&self.worker, self.queue.as_ref());
        let word = |result: Result<Value, ()>| result.unwrap_or(json!("failed"));
        let verdict = |result: bullmq::Result<Value>| match result {
            Ok(value) => value,
            Err(bullmq::Error::Unrecoverable(text)) => json!({"failed":text}),
            Err(bullmq::Error::Redis(_)) => json!({"failed":"with the error of the queue"}),
            Err(error) => panic!("{error}"),
        };
        match job {
            Job::TodoistPoll => word(todoist_jobs::poll(db).await),
            Job::TodoistManual => word(todoist_jobs::drain(db).await.map(Value::from)),
            Job::TodoistQueued(data) | Job::TodoistLate(data) => {
                let data: Value = serde_json::from_str(data).unwrap();
                let now = Utc::now().timestamp_millis() as u64;
                let late = matches!(job, Job::TodoistLate(_));
                let options = JobOptions {
                    timestamp: Some(if late { now - 60_000 } else { now }),
                    ..JobOptions::default()
                };
                let job = bullmq::Job::new("todoist-push", data, Some(options));
                verdict(queue_jobs::todoist_queued(db, queue, &job).await)
            }
            Job::GithubPoll => word(queue_jobs::github_round(db, &self.redis).await),
            Job::GithubManual => word(queue_jobs::github_by_hand(db, queue).await.map(Value::from)),
            Job::GithubQueued(data) => {
                let data = serde_json::from_str(data).unwrap();
                verdict(queue_jobs::github_queued(db, queue, &data).await)
            }
            Job::GithubAccount => word(github_jobs::drain(db).await.map(Value::from)),
            Job::TodoistAccount => {
                let exchange =
                    async |_, data: Value| todoist_jobs::connection::exchange(&data).await;
                let revoke =
                    async |_, access: String| todoist_jobs::connection::revoke(&access).await;
                word(
                    library_connection::drain(db, exchange, revoke)
                        .await
                        .map(Value::from),
                )
            }
            Job::Dispatch => {
                let (db, queue) = (db.clone(), self.queue.clone());
                let pump = effects::Pump::dispatch(db, queue.clone(), queue);
                // Each batch empties what is due, so the first look that finds nothing ends it.
                let due = "SELECT (SELECT count(*) FROM kamille_api_effects WHERE action LIKE 'todoist%')
                    +(SELECT count(*) FROM kamille_api_sync_jobs WHERE reason='setup' AND attempts=0)";
                let emptied = async {
                    while sqlx::query_scalar::<_, i64>(due)
                        .fetch_one(&self.owner)
                        .await
                        .unwrap()
                        > 0
                    {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                };
                let limit = Duration::from_secs(30);
                let done = tokio::time::timeout(limit, emptied).await;
                done.expect("the noted changes stay where they are");
                pump.stop().await;
                Value::Null
            }
            Job::Queue(state) => {
                self.queue_gets(state).await;
                Value::Null
            }
        }
    }

    /// A Redis without room refuses each change. One that has something else where the queue
    /// counts its jobs, or where it remembers the one of a person, refuses only those jobs.
    async fn queue_gets(&self, state: &str) {
        let refused = state.strip_prefix("takes no job for ");
        let next = Utc::now().timestamp_millis().to_string();
        let (room, count) = match state {
            "is full" => (1, None),
            "takes no job" => (0, Some("none".into())),
            _ if refused.is_some() || state == "works" => (0, Some(next)),
            other => panic!("{other}"),
        };
        let client = redis::Client::open(self.redis.url.as_str()).unwrap();
        let mut redis = client.get_multiplexed_async_connection().await.unwrap();
        let key = |rest: &str| format!("bull:{}:{rest}", self.queue.name());
        let mut all = redis::pipe();
        all.cmd("CONFIG").arg("SET").arg("maxmemory").arg(room);
        if let Some(count) = count {
            all.set(key("id"), count);
            for person in ["me", "other"] {
                let last = key(&format!("de:github-sync:{person}"));
                all.del(&last);
                if refused == Some(person) {
                    all.rpush(last, "something else");
                }
            }
        }
        all.exec_async(&mut redis).await.unwrap();
    }

    async fn play(&self, situation: &Situation) -> Vec<String> {
        let owner = &self.owner;
        let clock = Clock::now();
        let mut names = Names::new(&clock);
        self.prepare(&clock).await;
        sqlx::raw_sql(&clock.fill(situation.setup))
            .execute(owner)
            .await
            .unwrap();
        *self.service.0.lock().unwrap() = Some(Running {
            clock: clock.clone(),
            answer: situation.answer,
            job: 0,
            asked: vec![],
            before: HashMap::new(),
            unexpected: vec![],
        });
        let mut lines = vec![format!("# {}", situation.name)];
        let (mut last, mut waiting) = (HashMap::new(), BTreeMap::new());
        // What was there before belongs to the setup and not to a job.
        rows(owner, &mut names, &mut last).await;
        for (number, (job, before)) in situation.jobs.iter().enumerate() {
            match job {
                Job::GithubAccount => ticket(owner, "github", before).await,
                Job::TodoistAccount => ticket(owner, "todoist", before).await,
                _ => {
                    sqlx::raw_sql(&clock.fill(before))
                        .execute(owner)
                        .await
                        .unwrap();
                }
            }
            rows(owner, &mut names, &mut last).await;
            self.service.0.lock().unwrap().as_mut().unwrap().job = number;
            let mut result = self.run(*job).await;
            let (asked, unexpected) = {
                let mut running = self.service.0.lock().unwrap();
                let running = running.as_mut().unwrap();
                (
                    std::mem::take(&mut running.asked),
                    std::mem::take(&mut running.unexpected),
                )
            };
            assert_eq!(unexpected, Vec::<String>::new(), "{}", situation.name);
            names.replace(&mut result);
            // Without the quotes and the backslashes of the job's data.
            let job = format!("{job:?}")
                .replace("(\"", " ")
                .replace("\")", "")
                .replace('\\', "");
            lines.push(format!("{job} returns {result}"));
            for mut ask in asked {
                names.replace(&mut ask);
                lines.push(format!("  {ask}"));
            }
            lines.extend(queued(&self.queue, &mut names, &mut waiting).await);
            lines.extend(rows(owner, &mut names, &mut last).await);
        }
        self.queue.obliterate(true, 1000).await.unwrap();
        lines.push(String::new());
        lines
    }

    /// Two people with a Todoist and a GitHub account each. The jobs may only use the
    /// second one's where a situation connects it.
    async fn prepare(&self, clock: &Clock) {
        let owner = &self.owner;
        sqlx::raw_sql(
            "DELETE FROM kamille_api_provider_jobs; DELETE FROM app_problems;
             DELETE FROM public.\"user\" WHERE id IN ('me','other')",
        )
        .execute(owner)
        .await
        .unwrap();
        sqlx::raw_sql(&clock.fill(include_str!("productivity_jobs/accounts.sql")))
            .execute(owner)
            .await
            .unwrap();
        for (user, access, refresh) in [
            ("me", "first-access", "first-refresh"),
            ("other", "other-access", "other-refresh"),
        ] {
            let ((access, iv), (refresh, nonce)) =
                (key().seal(access).unwrap(), key().seal(refresh).unwrap());
            sqlx::query(
                "UPDATE integration_credentials c SET access_token_enc=$2,access_token_iv=$3,
                   refresh_token_enc=$4,refresh_token_iv=$5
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

/// A Redis of its own, that ends with the test.
struct Redis(Child);
impl Drop for Redis {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
async fn redis() -> (Redis, RedisConnectionOptions) {
    // Another process can take the port in between, also the same test on another database. The
    // password tells whose server answers.
    for _ in 0..5 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let password = uuid::Uuid::new_v4().simple().to_string();
        let server = Command::new("redis-server")
            .args(["--bind", "127.0.0.1", "--save", "", "--appendonly", "no"])
            .args(["--requirepass", &password])
            .args(["--port", &port.to_string(), "--dir"])
            .arg(env::temp_dir())
            .stdout(Stdio::null())
            .spawn()
            .expect("redis-server is not installed");
        let mut server = Redis(server);
        let url = format!("redis://:{password}@127.0.0.1:{port}");
        let client = redis::Client::open(url.as_str()).unwrap();
        for _ in 0..200 {
            if client.get_multiplexed_async_connection().await.is_ok() {
                return (server, RedisConnectionOptions::new().url(&url));
            }
            if server.0.try_wait().unwrap().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    panic!("Redis does not answer")
}

/// Each file of answers with its situations, and the text that is stored.
const FILES: [(&str, &[Situation], &str); 6] = [
    (
        "todoist",
        todoist::SITUATIONS,
        include_str!("productivity_jobs/todoist.txt"),
    ),
    (
        "todoist_push",
        todoist_push::SITUATIONS,
        include_str!("productivity_jobs/todoist_push.txt"),
    ),
    (
        "todoist_old",
        todoist_old::SITUATIONS,
        include_str!("productivity_jobs/todoist_old.txt"),
    ),
    (
        "todoist_problems",
        todoist_problems::SITUATIONS,
        include_str!("productivity_jobs/todoist_problems.txt"),
    ),
    (
        "github",
        github::SITUATIONS,
        include_str!("productivity_jobs/github.txt"),
    ),
    (
        "connections",
        connections::SITUATIONS,
        include_str!("productivity_jobs/connections.txt"),
    ),
];

/// Keeps a text that is not as stored, and where it is.
fn compare(file: &str, found: &str, expected: &str, different: &mut Vec<String>) {
    if found != expected {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/tmp");
        std::fs::create_dir_all(folder).unwrap();
        let path = format!("{folder}/productivity_jobs_{file}.txt");
        std::fs::write(&path, found).unwrap();
        different.push(format!(
            "{path} with src/jobs/productivity_jobs/{file}.txt:\n{}",
            kamille_platform::stored::difference(expected, found)
        ));
    }
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn todoist_and_github_sync_answers() {
    let connect = async |name: &str| {
        let options = PgPoolOptions::new().max_connections(1);
        let options = options.after_connect(|db, _| {
            Box::pin(async move {
                let utc = sqlx::query("SET timezone='UTC'")
                    .persistent(false)
                    .execute(db)
                    .await;
                utc.map(|_| ())
            })
        });
        options.connect(&env::var(name).unwrap()).await.unwrap()
    };
    let owner = connect("JOBS_OWNER_URL").await;
    let worker = connect("JOBS_WORKER_URL").await;
    let (_redis, redis) = redis().await;
    let queue = Arc::new(
        schedules::connect(schedules::primary(), &redis)
            .await
            .unwrap(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    kamille_platform::outside::stand_in_at(listener.local_addr().unwrap());
    let service: Service = (Arc::default(), owner.clone());
    let app = Router::new().fallback(stand_in).with_state(service.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let stage = Stage {
        owner,
        worker,
        redis,
        queue,
        service,
    };
    let only = env::var("JOBS_ONLY").unwrap_or_default();
    let mut different = vec![];
    for (file, situations, expected) in FILES {
        if !only.is_empty() && only != file {
            continue;
        }
        let mut lines = vec![];
        for situation in situations {
            lines.extend(stage.play(situation).await);
        }
        compare(file, &lines.join("\n"), expected, &mut different);
    }
    // Not right yet: behind a transaction pooler the next statement may come to another
    // connection, so with this setting nothing should stay prepared.
    if env::var("DATABASE_PREPARED_STATEMENTS").as_deref() == Ok("off") && only.is_empty() {
        let kept = "SELECT DISTINCT regexp_replace(statement,'\\s+',' ','g') FROM pg_prepared_statements ORDER BY 1";
        let kept: Vec<String> = sqlx::query_scalar(kept)
            .persistent(false)
            .fetch_all(&stage.worker)
            .await
            .unwrap();
        compare(
            "prepared",
            &(kept.join("\n") + "\n"),
            include_str!("productivity_jobs/prepared.txt"),
            &mut different,
        );
    }
    stage.queue.close().await;
    server.abort();
    assert!(
        different.is_empty(),
        "The jobs ask or leave something else. Compare {}",
        different.join("\nand ")
    );
}
