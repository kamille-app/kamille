//! What every job of films and shows asks TMDB and what it leaves behind, whole: the
//! requests in their order, what the job returns, and each row that is new or other than
//! before. `watching.txt` holds it for one scenario after another, so a move of the code
//! shows any difference. Imports from Letterboxd are not here, except when they expire.
//!
//! It has three parts, each with a database, a Redis and a process of its own: the jobs that
//! the clock starts, the loop that gets what somebody's shelf shows, and both without a key
//! for TMDB.
mod scenarios;
use super::*;
use chrono::{NaiveDate, NaiveDateTime, Timelike, Utc};
use regex::{Captures, Regex};
use scenarios::{LOOP, QUEUE, WITHOUT_KEY};
use std::{fmt::Write, sync::LazyLock};

/// One request, as TMDB sees it.
struct Ask<'a> {
    /// Such as `movie/1001`.
    what: &'a str,
    /// Which step of the scenario asks, from 0.
    step: usize,
}
enum Reply {
    /// What TMDB has for every film, show and season.
    Found,
    /// The same with other values.
    But(Value),
    Status(u16),
    /// With this `retry-after`.
    Limit(u16, &'static str),
    Text(&'static str),
    /// This happens in the database before the answer.
    Meanwhile(&'static str),
}
use Reply::{But, Found, Limit, Meanwhile, Status, Text};

#[derive(Clone, Copy)]
enum Work {
    /// The next turn of the catalogue.
    Warm,
    /// What happens once a night.
    Nightly,
    /// The loop, until nothing is left for it.
    Loop,
}
struct Step {
    work: Work,
    /// SQL before it.
    before: &'static str,
    /// SQL of another worker, which ends its transaction only after the step.
    during: &'static str,
}
const fn step(work: Work, before: &'static str) -> Step {
    Step {
        work,
        before,
        during: "",
    }
}
struct Scenario {
    name: &'static str,
    setup: &'static str,
    steps: &'static [Step],
    says: fn(&Ask) -> Reply,
}
fn plain(_: &Ask) -> Reply {
    Found
}

#[derive(Default)]
struct Running {
    says: Option<fn(&Ask) -> Reply>,
    step: usize,
    log: Vec<String>,
}
pub(super) struct Tmdb {
    running: Mutex<Running>,
    owner: PgPool,
}
fn found(what: &str) -> Value {
    let parts: Vec<_> = what.split('/').collect();
    let number = |text: &str| text.parse::<i64>().unwrap();
    match parts.as_slice() {
        ["movie", id] => {
            json!({"id":number(id),"title":format!("Film {id}"),"adult":false,"release_date":"2014-04-05","runtime":104,
            "poster_path":"/film.jpg","credits":{"crew":[{"id":9001,"name":"Dora Director","job":"Director"}],
            "cast":[{"id":9002,"name":"Ann Actor","character":"Kim","order":0}]}})
        }
        ["tv", id] => {
            json!({"id":number(id),"name":format!("Show {id}"),"adult":false,"first_air_date":"2016-06-07","status":"Ended",
            "number_of_seasons":2,"number_of_episodes":4,"seasons":[{"id":1,"season_number":1,"name":"One"},{"id":2,"season_number":2,"name":"Two"}]})
        }
        ["tv", _, "season", season] => {
            json!({"id":70+number(season),"season_number":number(season),"name":format!("Season {season}"),"air_date":"2016-06-07",
            "episodes":[{"id":701,"episode_number":1,"name":"Pilot","air_date":"2016-06-07","runtime":40},{"id":702,"episode_number":2}]})
        }
        ["configuration"] => {
            json!({"images":{"secure_base_url":"https://image.tmdb.org/t/p/","poster_sizes":["w342","w500"],"backdrop_sizes":["w1280"]}})
        }
        _ => json!({"unexpected":what}),
    }
}
impl Tmdb {
    pub(super) async fn answer(&self, what: &str, headers: &HeaderMap, query: &Value) -> Response {
        let token = headers[header::AUTHORIZATION].to_str().unwrap();
        let reply = {
            let mut running = self.running.lock().unwrap();
            let Some(what) = what.strip_prefix("GET api.themoviedb.org/3/") else {
                // Nobody asks for anything else, and nobody goes where a redirect leads.
                running.log.push(format!("asks {what}"));
                return StatusCode::NOT_FOUND.into_response();
            };
            running.log.push(format!("asks {what} {query} {token}"));
            let ask = Ask {
                what,
                step: running.step,
            };
            let reply = running.says.unwrap()(&ask);
            (reply, found(what))
        };
        let code = |code| StatusCode::from_u16(code).unwrap();
        match reply {
            (Found, usual) => Json(usual).into_response(),
            (But(Value::Object(other)), mut usual) => {
                usual.as_object_mut().unwrap().extend(other);
                Json(usual).into_response()
            }
            (But(other), _) => Json(other).into_response(),
            (Status(302), _) => {
                (StatusCode::FOUND, [(header::LOCATION, "/elsewhere")]).into_response()
            }
            (Status(status), _) => code(status).into_response(),
            (Limit(status, wait), _) => {
                (code(status), [(header::RETRY_AFTER, wait)]).into_response()
            }
            (Text(text), _) => text.into_response(),
            (Meanwhile(sql), usual) => {
                sqlx::raw_sql(sql).execute(&self.owner).await.unwrap();
                Json(usual).into_response()
            }
        }
    }
}

/// What differs from run to run gets a name. Every time in a scenario is some minutes or whole
/// days away, and a step takes seconds.
fn named(text: &str) -> String {
    static TIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?)(?:\+00:00)?|\d{4}-\d\d-\d\d")
            .unwrap()
    });
    let now = Utc::now().naive_utc();
    let named = TIME.replace_all(text, |found: &Captures| {
        let Some(at) = found.get(1) else {
            let day: NaiveDate = found[0].parse().unwrap();
            return match (day - now.date()).num_days() {
                0 => "<today>".into(),
                near if near.abs() < 300 => format!("<today {near:+} d>"),
                _ => found[0].to_owned(),
            };
        };
        let at: NaiveDateTime = at.as_str().parse().unwrap();
        let minutes = (at - now).num_seconds() as f64 / 60.0;
        match minutes {
            m if (-4.0..0.2).contains(&m) => "<now>".into(),
            m if (0.2..3.0).contains(&m) => "<now +2 min>".into(),
            m if m.abs() < 2000.0 => format!("<now {:+} min>", (m / 5.0).round() * 5.0),
            m if m.abs() < 400.0 * 1440.0 => format!("<now {:+} d>", (m / 1440.0).round()),
            _ => found[0].to_owned(),
        }
    });
    named.into_owned()
}

struct Stage {
    rehearsal: Rehearsal,
    tmdb: Arc<Tmdb>,
    rows: BTreeMap<String, Value>,
    lines: Vec<String>,
}
impl Stage {
    async fn sql(&self, sql: &str) {
        let done = sqlx::raw_sql(sql).execute(&self.rehearsal.owner).await;
        done.unwrap_or_else(|error| panic!("{error} in {sql}"));
    }
    async fn read(&self) -> BTreeMap<String, Value> {
        let rows: Vec<(String, Value)> = sqlx::query_as("SELECT * FROM watching_test.rows()")
            .fetch_all(&self.rehearsal.owner)
            .await
            .unwrap();
        let count = rows.len();
        let rows: BTreeMap<_, _> = rows.into_iter().collect();
        assert_eq!(rows.len(), count, "two rows with one name");
        rows
    }
    /// What is new, other or gone since the last time.
    async fn changes(&mut self) {
        let rows = self.read().await;
        for (name, row) in &rows {
            let old = self.rows.get(name);
            if old == Some(row) {
                continue;
            }
            let Some(fields) = row.as_object() else {
                self.lines.push(format!("  {name}: {row}"));
                continue;
            };
            let fields = fields.iter().filter(|(field, value)| match old {
                Some(old) => old[*field] != **value,
                None => !value.is_null(),
            });
            let fields: serde_json::Map<_, _> =
                fields.map(|(k, v)| (k.clone(), v.clone())).collect();
            let sign = if old.is_some() { '~' } else { '+' };
            let line = format!("  {sign} {name} {}", Value::Object(fields));
            self.lines.push(named(&line));
        }
        for name in self.rows.keys().filter(|name| !rows.contains_key(*name)) {
            self.lines.push(format!("  - {name}"));
        }
        self.rows = rows;
    }
    /// Run a job through its queue, and keep how it ended.
    async fn job(&mut self, name: &str) {
        let queue = self.rehearsal.queue(name);
        let id = queue.add(name, json!({})).await.unwrap().id().to_owned();
        let deadline = Instant::now() + Duration::from_secs(90);
        let job = loop {
            let job = queue.get_job(&id).await.unwrap().unwrap();
            let state = job.get_state().await.unwrap();
            if matches!(state, JobState::Completed | JobState::Failed) {
                // It may have ended since it was read.
                break queue.get_job(&id).await.unwrap().unwrap();
            }
            assert!(Instant::now() < deadline, "{name} does not end");
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        let line = match job.failed_reason() {
            "" => format!("  returns {}", job.returnvalue()),
            reason => format!("  fails: {reason}"),
        };
        self.lines.push(line);
    }
    /// The notifications that it wants to send. Their worker does not run here.
    async fn alerts(&mut self) {
        let queue = self.rehearsal.queue("push-alert");
        let mut lines = vec![];
        for job in queue.get_jobs(&["waiting"], 0, -1, true).await.unwrap() {
            let mut data = job.data().clone();
            let sent: String =
                sqlx::query_scalar("SELECT user_id FROM public.notifications WHERE id=$1::uuid")
                    .bind(data["notificationId"].as_str().unwrap())
                    .fetch_one(&self.rehearsal.owner)
                    .await
                    .unwrap();
            data["notificationId"] = json!(format!("<the one for {sent}>"));
            let at = chrono::DateTime::from_timestamp_millis(data["at"].as_i64().unwrap());
            data["at"] = json!(at.unwrap().naive_utc());
            let attempts = job.opts().attempts;
            let line = format!("  adds {} {data} {attempts:?}", job.name());
            lines.push(named(&line));
            queue.remove(job.id()).await.unwrap();
        }
        // The people come in no order.
        lines.sort();
        self.lines.extend(lines);
    }
    /// Wait until the loop has nothing to do. It takes one job after another, so when it has
    /// taken one that comes last, everything before that is done. Only what it does not keep
    /// for itself counts.
    async fn drain(&self) {
        let deadline = Instant::now() + Duration::from_secs(90);
        let one =
            |sql: &'static str| sqlx::query_scalar::<_, bool>(sql).fetch_one(&self.rehearsal.owner);
        loop {
            self.sql("INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload) VALUES(gen_random_uuid(),'last','refresh-shows','{}')")
                .await;
            while one(
                "SELECT EXISTS(SELECT FROM public.kamille_api_media_jobs WHERE user_id='last')",
            )
            .await
            .unwrap()
            {
                assert!(Instant::now() < deadline, "the loop does not end");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            // Another worker has these.
            let left = "SELECT EXISTS(SELECT FROM public.kamille_api_media_jobs WHERE id IN
                (SELECT id FROM public.kamille_api_media_jobs WHERE available_at<=now() FOR UPDATE SKIP LOCKED))";
            if !one(left).await.unwrap() {
                return;
            }
        }
    }
    async fn step(&mut self, step: &Step) {
        if !step.before.is_empty() {
            self.sql(step.before).await;
            self.rows = self.read().await;
        }
        let mut other = self.rehearsal.owner.begin().await.unwrap();
        if !step.during.is_empty() {
            sqlx::raw_sql(step.during)
                .execute(&mut *other)
                .await
                .unwrap();
        }
        let first = self.lines.len() + 1;
        match step.work {
            Work::Warm => {
                self.lines.push("The next turn of the catalogue".into());
                self.job("media-catalog-warm").await;
            }
            Work::Nightly => {
                self.lines.push("The work of a night".into());
                self.job("tmdb-catalog-refresh").await;
                self.alerts().await;
            }
            Work::Loop => {
                self.lines.push("The loop".into());
                self.sql("SELECT watching_test.go()").await;
                self.drain().await;
            }
        }
        let log = {
            let mut running = self.tmdb.running.lock().unwrap();
            running.step += 1;
            std::mem::take(&mut running.log)
        };
        let log = log.into_iter().map(|line| format!("  {line}"));
        self.lines.splice(first..first, log);
        self.changes().await;
        if !step.during.is_empty() {
            self.sql("SELECT watching_test.again()").await;
        }
        other.rollback().await.unwrap();
    }
    async fn play(&mut self, scenario: &Scenario) -> Vec<String> {
        loop {
            let hour = |now: chrono::DateTime<Utc>| (now.date_naive(), now.hour());
            let began = hour(Utc::now());
            self.sql("SELECT watching_test.start()").await;
            self.sql(scenario.setup).await;
            self.rows = self.read().await;
            *self.tmdb.running.lock().unwrap() = Running {
                says: Some(scenario.says),
                ..Default::default()
            };
            self.lines = vec![format!("# {}", scenario.name)];
            for step in scenario.steps {
                self.step(step).await;
            }
            // The catalogue counts for a day, and a problem for an hour. When one ends in
            // between, all of it happens again.
            if hour(Utc::now()) == began {
                return std::mem::take(&mut self.lines);
            }
        }
    }
}

#[tokio::test]
#[ignore = "isolated database, local Redis and local services only"]
async fn watching_jobs_answer() {
    assert!(schedules::standalone());
    let part = env::var("WATCHING_PART").unwrap();
    let (scenarios, database) = match part.as_str() {
        "queue" => (QUEUE, "/km_watching_jobs"),
        "loop" => (LOOP, "/km_watching_loop_jobs"),
        "without a key" => (WITHOUT_KEY, "/km_watching_without_key_jobs"),
        _ => panic!("{part}"),
    };
    only_here("/0", database);
    let owner: url::Url = env::var("JOBS_OWNER_URL").unwrap().parse().unwrap();
    assert_eq!(
        (owner.host_str(), owner.path()),
        (Some("127.0.0.1"), database)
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
    sqlx::raw_sql(include_str!("watching.sql"))
        .execute(&owner)
        .await
        .unwrap();
    let tmdb = Arc::new(Tmdb {
        running: Mutex::default(),
        owner: owner.clone(),
    });
    let outside = Arc::new(Outside {
        films: Some(tmdb.clone()),
        ..Default::default()
    });
    let services = serve(outside.clone()).await;
    let conn = RedisConnectionOptions::new().url(env::var("REDIS_URL").unwrap());
    postpone(&conn).await;
    let mut queues = BTreeMap::new();
    for name in schedules::QUEUES {
        queues.insert(name, schedules::connect(name, &conn).await.unwrap());
    }
    let runtime = start(Some(NoPlans), NoFiles)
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
        tmdb,
        rows: BTreeMap::new(),
        lines: vec![],
    };
    let mut found = String::new();
    for scenario in scenarios {
        for line in stage.play(scenario).await {
            writeln!(found, "{line}").unwrap();
        }
    }
    assert_eq!(*caught.lock().unwrap(), Vec::<String>::new());
    runtime.stop().await;
    services.abort();
    let begins = format!("## {part}\n");
    let stored = include_str!("watching.txt")
        .split_once(&begins)
        .map_or("", |(_, rest)| rest.split("## ").next().unwrap());
    if found != stored {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/tmp");
        std::fs::create_dir_all(folder).unwrap();
        let file = format!("{folder}/watching-jobs-{}.txt", part.replace(' ', "-"));
        std::fs::write(&file, &found).unwrap();
        panic!(
            "The jobs ask or leave something else. Compare {file} with the part `{part}` of consumers/watching.txt.\n{}",
            kamille_platform::stored::difference(stored, &found)
        );
    }
}
