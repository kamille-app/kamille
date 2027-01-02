//! What the jobs of health ask other services and what they leave in the database,
//! whole. `health_answers/*.txt` hold it, a line for each request and each row that came
//! or went, so a move of the code shows any difference. `scripts/queue-maintenance.sh`
//! prepares the database.
use super::{calendar, whoop};
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Days, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};
use kamille_platform::{integration_key::Key, outside, settings, stored};
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use sqlx::{PgPool, Row, postgres::PgPoolOptions};
use std::{
    collections::{BTreeMap, HashMap},
    env,
    sync::{Arc, LazyLock, Mutex},
};
use uuid::Uuid;

mod calendars;
mod days;
mod phone;
mod sky;

/// The account of `me`, and the one of a second person.
const ACCOUNT: &str = "a0000000-0000-4000-8000-000000000001";
const SECOND: &str = "a0000000-0000-4000-8000-000000000002";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Job {
    WhoopPoll,
    /// A sync that the person asked for.
    WhoopDrain,
    WhoopLink,
    CalendarPoll,
    CalendarRequest,
    CalendarLink,
    Weather,
    /// What the weather job does with an answer, which no test can give it.
    WeatherStore,
    ErasePhone,
}
impl Job {
    /// The one place that knows where the jobs are.
    async fn run(self, db: &PgPool) -> Result<Value, ()> {
        match self {
            Job::WhoopPoll => whoop::poll(db).await,
            Job::WhoopDrain => whoop::drain(db, false).await.map(Value::from),
            Job::WhoopLink => whoop::drain(db, true).await.map(Value::from),
            Job::CalendarPoll => calendar::poll(db).await,
            Job::CalendarRequest => calendar::request(db).await.map(Value::from),
            Job::CalendarLink => calendar::connection::drain(db).await.map(Value::from),
            Job::Weather => kamille_health::finalize_weather(db).await.map_err(|_| ()),
            Job::WeatherStore => sky::store(db).await,
            Job::ErasePhone => kamille_health::erase_phones(db).await.map_err(|_| ()),
        }
    }
    /// The service of a job that connects an account.
    fn link(self) -> Option<&'static str> {
        match self {
            Job::WhoopLink => Some("whoop"),
            Job::CalendarLink => Some("google-calendar"),
            _ => None,
        }
    }
}

/// One request, as the stand-in for the services sees it.
struct Ask<'a> {
    /// The address without the service and the version of its interface.
    path: &'a str,
    query: &'a BTreeMap<String, String>,
    token: &'a str,
    /// Which job of the scenario asks, from 0.
    job: usize,
    /// How often this job has asked for this path before.
    before: usize,
    today: NaiveDate,
}
impl Ask<'_> {
    fn query(&self, name: &str) -> &str {
        self.query.get(name).map_or("", String::as_str)
    }
    /// A time of a day that is so many days from today, in UTC.
    fn at(&self, day: i64, time: &str) -> String {
        format!("{}T{time}:00Z", self.day(day))
    }
    fn day(&self, day: i64) -> NaiveDate {
        self.today + Duration::days(day)
    }
}
enum Reply {
    Data(Value),
    Status(u16),
    Refused(u16, Value),
    /// An answer with this `Retry-After`.
    Wait(u16, &'static str, Value),
    Broken,
    /// Nothing until the job gives up.
    Slow,
    /// A good answer, but only after the job has to have given up.
    Late(Value),
    /// An answer that sends the job somewhere else.
    Moved(&'static str),
    /// Something that happens in the database before this answer comes.
    Meanwhile(&'static str, Value),
}
use Reply::{Broken, Data, Late, Meanwhile, Moved, Refused, Slow, Status, Wait};

struct Scenario {
    name: &'static str,
    /// Changes the account before the first job.
    setup: &'static str,
    /// Each job with SQL that runs before it, or with what a person connects.
    jobs: &'static [(Job, &'static str)],
    answer: fn(&Ask) -> Option<Reply>,
}

/// The scenarios with one stored file.
struct Group {
    name: &'static str,
    stored: &'static str,
    /// The service whose account the person has.
    service: Option<&'static str>,
    tables: &'static [&'static str],
    scenarios: &'static [Scenario],
}

/// A person asks for a sync.
const ASKED: &str = "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason)
    SELECT id,gen_random_uuid(),'manual' FROM integration_accounts";
const EXPIRED: &str =
    "UPDATE integration_credentials SET expires_at=(now() AT TIME ZONE 'UTC')-interval '1 minute'";
/// Somebody else, whose account comes after the first one.
const TWIN: &str = "INSERT INTO \"user\"(id,name,email,created_at,updated_at) VALUES('twin','Twin','twin@example.test',now(),now());
    INSERT INTO account_feature_flags(user_id,flag,enabled_at) VALUES('twin','google_calendar',now());
    CREATE TEMP TABLE twin AS SELECT (jsonb_populate_record(a,jsonb_build_object('id','a0000000-0000-4000-8000-000000000002','user_id','twin','external_account_id','twin'))).* FROM integration_accounts a;
    INSERT INTO integration_accounts SELECT * FROM twin;
    INSERT INTO integration_sync_state SELECT (jsonb_populate_record(s,jsonb_build_object('id',gen_random_uuid(),'account_id',twin.id))).* FROM integration_sync_state s,twin;
    INSERT INTO integration_credentials SELECT (jsonb_populate_record(s,jsonb_build_object('id',gen_random_uuid(),'account_id',twin.id))).* FROM integration_credentials s,twin;
    DROP TABLE twin";
/// The person has seen what they were told, so that it shows when they are told again.
const SEEN: &str = "UPDATE notifications SET created_at=current_date-1,read_at=current_date-1";
/// What a new connection changes while a job runs. The two tokens change places, so that
/// the new ones differ from the old ones.
const CONNECTED: &str = "UPDATE integration_credentials SET id=gen_random_uuid(),
      access_token_enc=refresh_token_enc,access_token_iv=refresh_token_iv,
      refresh_token_enc=access_token_enc,refresh_token_iv=access_token_iv";

/// What the stand-in knows while a job runs.
struct Running {
    today: NaiveDate,
    answer: fn(&Ask) -> Option<Reply>,
    job: usize,
    asked: Vec<Value>,
    before: HashMap<String, usize>,
}
/// The jobs that run, and the database for what happens meanwhile.
type Service = (Arc<Mutex<Option<Running>>>, PgPool);

async fn stand_in(State((service, owner)): State<Service>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = String::from_utf8(to_bytes(body, 8192).await.unwrap().into()).unwrap();
    let url = url::Url::parse(&format!("http://local{}", parts.uri)).unwrap();
    let query: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
    let token = parts.headers.get("authorization");
    let token = token.map_or("", |token| token.to_str().unwrap());
    let address = url.path().trim_start_matches('/');
    let path = [
        "api.prod.whoop.com/developer/v2/",
        "www.googleapis.com/calendar/v3/",
        "api.open-meteo.com/v1/",
    ];
    let path = path.iter().find_map(|base| address.strip_prefix(base));
    // The first two have only one other address, which gives tokens.
    let path = path.unwrap_or("token");
    let form: BTreeMap<String, String> = url::form_urlencoded::parse(body.as_bytes())
        .into_owned()
        .collect();
    let mut asked = json!({"request":format!("{} {address}", parts.method)});
    for (name, value) in [("query", json!(query)), ("form", json!(form))] {
        if value != json!({}) {
            asked[name] = value;
        }
    }
    if !token.is_empty() {
        asked["token"] = json!(token);
    }
    let reply = {
        let mut running = service.lock().unwrap();
        let running = running.as_mut().unwrap();
        running.asked.push(asked);
        let before = running.before.entry(path.to_owned()).or_default();
        let ask = Ask {
            path,
            query: &query,
            token,
            job: running.job,
            before: *before,
            today: running.today,
        };
        *before += 1;
        (running.answer)(&ask).unwrap_or_else(|| panic!("{} {address}", parts.method))
    };
    let code = |code| StatusCode::from_u16(code).unwrap();
    match reply {
        Data(data) => axum::Json(data).into_response(),
        Status(status) => (code(status), "{}").into_response(),
        Refused(status, data) => (code(status), axum::Json(data)).into_response(),
        Wait(status, time, data) => {
            (code(status), [("retry-after", time)], axum::Json(data)).into_response()
        }
        Broken => "<html>".into_response(),
        Slow => {
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            Response::new(Body::empty())
        }
        Late(data) => {
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            axum::Json(data).into_response()
        }
        Moved(place) => (StatusCode::FOUND, [("location", place)]).into_response(),
        Meanwhile(sql, data) => {
            sqlx::raw_sql(sql).execute(&owner).await.unwrap();
            axum::Json(data).into_response()
        }
    }
}

/// Only what a scenario gives has whole minutes, and is named by its day and time. The
/// other times come from the clock, and are right to five minutes.
struct Times {
    start: DateTime<Utc>,
    /// The day it is for the person, in the zone of `zone`.
    local: NaiveDate,
}
impl Times {
    fn day(&self, day: NaiveDate) -> Option<String> {
        let days = (day - self.start.date_naive()).num_days();
        (days.abs() < 400).then(|| match days {
            0 => "<today>".to_owned(),
            _ => format!("<today {days:+}>"),
        })
    }
    fn time(&self, at: NaiveDateTime) -> Option<String> {
        if at.date() == self.local && at.time() == NaiveTime::from_hms_opt(12, 0, 0).unwrap() {
            return Some("<the day of the person>".into());
        }
        if at.second() == 0 && at.nanosecond() == 0 {
            let day = self.day(at.date())?;
            return Some(format!("{day} {}", at.format("%H:%M")));
        }
        let minutes = (at - self.start.naive_utc()).num_seconds() as f64 / 60.;
        let minutes = (minutes / 5.).round() * 5.;
        (minutes.abs() < 400. * 1440.).then(|| match minutes {
            0. => "<now>".to_owned(),
            _ => format!("<now {minutes:+} min>"),
        })
    }
    fn text(&self, text: &str) -> String {
        static TIME: LazyLock<Regex> = LazyLock::new(|| {
            let day = r"\d{4}-\d\d-\d\d";
            let time = r"T\d\d:\d\d:\d\d(?:\.\d+)?";
            Regex::new(&format!(r"({day}{time})(?:\+00:00|Z)?|\b({day})\b")).unwrap()
        });
        let named = TIME.replace_all(text, |found: &Captures| {
            let name = match (found.get(1), found.get(2)) {
                (Some(at), _) => self.time(at.as_str().parse().unwrap()),
                (_, Some(day)) => day.as_str().parse().ok().and_then(|day| self.day(day)),
                _ => None,
            };
            name.unwrap_or_else(|| found[0].to_owned())
        });
        named.into_owned()
    }
    fn replace(&self, value: &mut Value) {
        match value {
            Value::String(text) => {
                let id = text.len() == 36 && Uuid::parse_str(text).is_ok();
                *text = match text.as_str() {
                    ACCOUNT => "first".into(),
                    SECOND => "second".into(),
                    _ if id => "<id>".into(),
                    _ => self.text(text),
                };
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.replace(item)),
            Value::Object(fields) => fields.values_mut().for_each(|item| self.replace(item)),
            _ => {}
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

/// The rows that came and those that went since the last job.
async fn rows(
    owner: &PgPool,
    times: &Times,
    tables: &[&'static str],
    last: &mut Vec<String>,
) -> Vec<String> {
    let mut rows = vec![];
    for table in tables {
        let sql = match *table {
            // A source has a new id in each run, and these tables of the phone are large.
            "calendar_events" => calendars::EVENTS.into(),
            "apple_health_streams" | "apple_health_samples" => phone::counts(table),
            _ => format!("SELECT to_jsonb(t) FROM public.{table} t"),
        };
        let found: Vec<Value> = sqlx::query_scalar(&sql).fetch_all(owner).await.unwrap();
        for mut row in found {
            let fields = row.as_object_mut().unwrap();
            open(fields);
            // The hour of a problem is that of the run.
            fields.remove("hour");
            fields.retain(|_, value| !value.is_null());
            sky::far(fields, times);
            times.replace(&mut row);
            rows.push(format!("{table} {row}"));
        }
    }
    rows.sort();
    let mut lines = vec![];
    let mut gone = last.clone();
    for row in &rows {
        match gone.iter().position(|old| old == row) {
            Some(place) => drop(gone.remove(place)),
            None => lines.push(format!("  + {row}")),
        }
    }
    let gone = gone.iter().map(|row| format!("  - {row}"));
    let lines = gone.chain(lines).collect();
    *last = rows;
    lines
}

/// A ticket of the website, as it asks the worker to connect or to disconnect.
async fn ticket(owner: &PgPool, service: &str, what: &str) {
    let id = Uuid::new_v4();
    let (user, code) = match what {
        "someone else" => ("them", "code"),
        _ => ("me", what),
    };
    let verifier = if what == "short" { 42 } else { 43 };
    let text = json!({"id":id,"user":user,"provider":service,"operation":"link",
        "data":{"code":code,"verifier":"v".repeat(verifier)}});
    let (cipher, nonce) = key().seal(&text.to_string()).unwrap();
    let operation = if matches!(what, "unlink" | "calendar") {
        what
    } else {
        "link"
    };
    sqlx::query(
        "INSERT INTO kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
         VALUES($1,'me',$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(service)
    .bind(operation)
    .bind(cipher)
    .bind(nonce)
    .execute(owner)
    .await
    .unwrap();
}

/// A zone whose day is not that of UTC at the moment, and its hours.
fn zone(now: DateTime<Utc>) -> (&'static str, i64) {
    if now.hour() < 12 {
        ("Etc/GMT+12", -12)
    } else {
        ("Pacific/Kiritimati", 14)
    }
}

/// A day may not end while a scenario runs, and no clock of a job may show a whole
/// minute, which only the times of a scenario have.
async fn wait() {
    loop {
        let now = Utc::now();
        // The nearest places of the weather are some seconds apart.
        let midnight =
            (now.hour() == 23 && now.minute() >= 57) || now.num_seconds_from_midnight() < 60;
        if !midnight && (1..58).contains(&now.second()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

async fn prepare(owner: &PgPool, group: &Group, scenario: &Scenario, times: &Times) {
    let (zone, _) = zone(times.start);
    sqlx::raw_sql(
        "DELETE FROM kamille_api_provider_jobs; DELETE FROM app_problems; DELETE FROM weather_days;
         DELETE FROM apple_health_samples; DELETE FROM apple_health_streams; DELETE FROM apple_health_connections;
         DELETE FROM public.\"user\" WHERE id IN ('me','twin','third','fourth');
         INSERT INTO public.\"user\"(id,name,email,created_at,updated_at) VALUES('me','Me','me@example.test',now(),now());
         INSERT INTO account_feature_flags(user_id,flag,enabled_at) VALUES('me','google_calendar',now())",
    )
    .execute(owner)
    .await
    .unwrap();
    if let Some(service) = group.service {
        let ((access, iv), (refresh, nonce)) =
            (key().seal("first").unwrap(), key().seal("old").unwrap());
        let long_ago = (times.start.date_naive() - Days::new(30)).and_time(NaiveTime::MIN);
        sqlx::query(
            "WITH a AS (INSERT INTO integration_accounts(id,user_id,provider_slug,external_account_id,status,scopes,created_at,updated_at)
               VALUES($1::uuid,'me',$2,'me','connected','{}',$3,$3) RETURNING id),
             s AS (INSERT INTO integration_sync_state(account_id,mode,created_at,updated_at) SELECT id,'polling',$3,$3 FROM a)
             INSERT INTO integration_credentials(account_id,kind,access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv,expires_at,created_at,updated_at)
               SELECT id,'oauth',$4,$5,$6,$7,(now() AT TIME ZONE 'UTC')+interval '1 hour',$3,$3 FROM a",
        )
        .bind(ACCOUNT)
        .bind(service)
        .bind(long_ago)
        .bind(access)
        .bind(iv)
        .bind(refresh)
        .bind(nonce)
        .execute(owner)
        .await
        .unwrap();
    }
    let setup = scenario.setup.replace("@zone", zone);
    sqlx::raw_sql(&setup).execute(owner).await.unwrap();
    // The second person has other tokens, so each request shows whose it is.
    let ((access, iv), (refresh, nonce)) = (
        key().seal("of the twin").unwrap(),
        key().seal("old of the twin").unwrap(),
    );
    sqlx::query(
        "UPDATE integration_credentials SET access_token_enc=$2,access_token_iv=$3,
           refresh_token_enc=$4,refresh_token_iv=$5 WHERE account_id=$1::uuid",
    )
    .bind(SECOND)
    .bind(access)
    .bind(iv)
    .bind(refresh)
    .bind(nonce)
    .execute(owner)
    .await
    .unwrap();
}

/// Requests that are the same take one line.
fn lines(asked: Vec<Value>) -> Vec<String> {
    let mut lines: Vec<(String, usize)> = vec![];
    for ask in asked {
        let line = ask.to_string();
        match lines.last_mut() {
            Some((last, count)) if *last == line => *count += 1,
            _ => lines.push((line, 1)),
        }
    }
    let lines = lines.into_iter();
    lines
        .map(|(line, count)| match count {
            1 => format!("  {line}"),
            _ => format!("  {count} times {line}"),
        })
        .collect()
}

async fn play(
    (owner, worker): (&PgPool, &PgPool),
    (service, proxy): (&Service, &Mutex<Vec<String>>),
    group: &Group,
    scenario: &Scenario,
) -> Vec<String> {
    wait().await;
    let start = Utc::now();
    let local = (start + Duration::hours(zone(start).1)).date_naive();
    let times = Times { start, local };
    prepare(owner, group, scenario, &times).await;
    *service.0.lock().unwrap() = Some(Running {
        today: start.date_naive(),
        answer: scenario.answer,
        job: 0,
        asked: vec![],
        before: HashMap::new(),
    });
    let mut all = vec![format!("# {}", scenario.name)];
    let mut last = vec![];
    rows(owner, &times, group.tables, &mut last).await;
    for (number, (job, before)) in scenario.jobs.iter().enumerate() {
        wait().await;
        match job.link() {
            Some(_) if before.is_empty() => {}
            Some(service) => ticket(owner, service, before).await,
            None if *before == "calendar" => ticket(owner, "google-calendar", before).await,
            None => {
                sqlx::raw_sql(before).execute(owner).await.unwrap();
            }
        }
        {
            let mut service = service.0.lock().unwrap();
            let running = service.as_mut().unwrap();
            running.job = number;
            running.before.clear();
        }
        let result = job.run(worker).await;
        let mut asked = {
            let mut service = service.0.lock().unwrap();
            std::mem::take(&mut service.as_mut().unwrap().asked)
        };
        asked.iter_mut().for_each(|ask| times.replace(ask));
        let outcome: Vec<Option<Value>> =
            sqlx::query_scalar("DELETE FROM kamille_api_provider_jobs RETURNING outcome")
                .fetch_all(owner)
                .await
                .unwrap();
        let result = result.unwrap_or(json!("failed"));
        all.push(format!("{job:?} returns {result}"));
        all.extend(lines(asked));
        let proxied = std::mem::take(&mut *proxy.lock().unwrap());
        all.extend(proxied.iter().map(|line| format!("  {line}")));
        all.extend(
            outcome
                .iter()
                .map(|outcome| format!("  outcome {}", json!(outcome))),
        );
        all.extend(rows(owner, &times, group.tables, &mut last).await);
    }
    all
}

// A process has one stand-in, so each of these needs its own.

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn whoop_asks_and_leaves_the_same() {
    compare(&[&days::GROUP], &days::NOT_SET_UP).await;
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn calendar_asks_and_leaves_the_same() {
    compare(&[&calendars::GROUP], &calendars::NOT_SET_UP).await;
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn weather_and_phone_ask_and_leave_the_same() {
    compare(&[&sky::GROUP, &phone::GROUP], &sky::GROUP).await;
}

/// Play the scenarios of these groups, or those of an installation that has none of the
/// services, and compare with what is stored.
async fn compare(groups: &[&Group], not_set_up: &Group) {
    let connect = async |name: &str| {
        let options = PgPoolOptions::new().max_connections(1);
        let options = options.after_connect(|db, _| {
            Box::pin(async move {
                // This way it does not stay prepared, and the end of `compare` sees only jobs.
                let utc = sqlx::query("SET timezone='UTC'").persistent(false);
                utc.execute(db).await.map(|_| ())
            })
        });
        options.connect(&env::var(name).unwrap()).await.unwrap()
    };
    let owner = connect("JOBS_OWNER_URL").await;
    let worker = connect("JOBS_WORKER_URL").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    outside::stand_in_at(listener.local_addr().unwrap());
    // A request that leaves the machine ends at this proxy.
    let proxy = super::consumers::trap().await;
    let service: Service = (Arc::default(), owner.clone());
    let app = Router::new().fallback(stand_in);
    let app = app.with_state(service.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let set_up = settings::read("WHOOP_CLIENT_ID").is_some();
    let groups = if set_up { groups } else { &[not_set_up] };
    let mut differ = vec![];
    for group in groups {
        let mut found = String::new();
        for scenario in group.scenarios {
            let lines = play((&owner, &worker), (&service, &proxy), group, scenario).await;
            found += &(lines.join("\n") + "\n");
        }
        if found != group.stored {
            let file = env::temp_dir().join(format!("health_answers_{}.txt", group.name));
            std::fs::write(&file, &found).unwrap();
            differ.push(format!(
                "{} with src/jobs/health_answers/{}.txt:\n{}",
                file.display(),
                group.name,
                stored::difference(group.stored, &found)
            ));
        }
    }
    server.abort();
    // Behind a transaction pooler the next statement may come to another connection. The jobs of
    // the weather and the phone follow the setting. Add the others as soon as they do.
    if env::var("DATABASE_PREPARED_STATEMENTS").as_deref() == Ok("off") {
        let kept = sqlx::raw_sql("SELECT statement FROM pg_prepared_statements");
        let kept = kept.fetch_all(&worker).await.unwrap();
        let kept: Vec<String> = kept.iter().map(|row| row.get(0)).collect();
        let follows = |group: &&Group| ["weather", "phone"].contains(&group.name);
        assert_eq!(groups.iter().all(follows), kept.is_empty(), "{kept:#?}");
    }
    assert!(
        differ.is_empty(),
        "The jobs ask or leave something else. Compare {}",
        differ.join("\nand ")
    );
}
