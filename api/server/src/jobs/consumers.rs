//! Every background job, through the workers that a complete installation starts.
//! One local server answers for the outside services. All other requests end at a
//! proxy that notes them and answers nothing.

// books
mod books;
// watching
mod watching;

use super::{schedules::JOBS, *};
use crate::identity::Delivery;
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode, Version, header},
    response::{IntoResponse, Response},
};
use bullmq::{Queue, job_scheduler::RepeatOptions, types::JobState};
use chrono::Datelike;
use kamille_platform::files;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Mutex,
};
use tokio::{io::AsyncReadExt, net::TcpListener, time::Instant};
use uuid::Uuid;

const MAIL: &str = "POST mail.invalid/messages";
/// Takes the place of the sender of summaries, which stays off in this process.
/// Only a clear answer is a delivery. After any other one nobody knows.
pub(super) async fn summary_email(to: &str, subject: &str, html: String, text: String) -> Delivery {
    let message = json!({"to":to,"subject":subject,"html":html,"text":text});
    let request = reqwest::Client::new()
        .post(service("https://mail.invalid/messages"))
        .json(&message);
    match request.send().await {
        Ok(answer) if answer.status().is_success() => Delivery::Sent,
        _ => Delivery::Unknown,
    }
}

const FORECAST: &str = "GET api.open-meteo.com/v1/forecast";

const PHONE: &str = "00000000-0000-4000-8000-000000000010";
const NOTICE: &str = "00000000-0000-4000-8000-000000000012";
const ADDRESS: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// What the stored credential of every connection decrypts to.
const TOKEN: &str = "synthetic-only";
/// The stored pair of a connection whose access has run out.
const EXPIRED_ACCESS: &str = "expired-access";
const REFRESH: &str = "first-refresh";
/// What a provider gives for it.
const RENEWED: &str = "renewed-access";
const ROTATED: &str = "rotated-refresh";

struct Seen {
    /// Method, service and path, and the operation where one path has several.
    what: String,
    version: Version,
    headers: HeaderMap,
    /// Or the parameters in the address of a GET request.
    body: Value,
}
#[derive(Default)]
struct Outside {
    seen: Mutex<Vec<Seen>>,
    /// The address of every request, for the search for secrets at the end.
    addresses: Mutex<Vec<String>>,
    unexpected: Mutex<Vec<String>>,
    failing: Mutex<Vec<(String, StatusCode, Value)>>,
    /// Answers every request instead, in the test of the jobs of books.
    books: Option<Arc<books::Hardcover>>,
    /// The same in the test of the jobs of films and shows.
    films: Option<Arc<watching::Tmdb>>,
}
impl Outside {
    /// The next request like this gets an error. The one after it does not.
    fn fail(&self, what: &str, status: StatusCode, body: Value) {
        self.failing
            .lock()
            .unwrap()
            .push((what.into(), status, body));
    }
    fn take(&self) -> Vec<Seen> {
        assert!(self.failing.lock().unwrap().is_empty(), "no request failed");
        assert_eq!(*self.unexpected.lock().unwrap(), Vec::<String>::new());
        std::mem::take(&mut self.seen.lock().unwrap())
    }
}
fn names(seen: &[Seen]) -> Vec<&str> {
    seen.iter().map(|s| s.what.as_str()).collect()
}

async fn answer(State(outside): State<Arc<Outside>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.unwrap();
    let kind = parts.headers.get(header::CONTENT_TYPE);
    let form = kind.is_some_and(|v| v == "application/x-www-form-urlencoded");
    let body = if form || parts.method == Method::GET {
        let parameters = parts.uri.query().unwrap_or_default().as_bytes();
        let fields = url::form_urlencoded::parse(if form { &bytes } else { parameters });
        json!(fields.into_owned().collect::<BTreeMap<String, String>>())
    } else {
        serde_json::from_slice(&bytes).unwrap_or_default()
    };
    // The push service has a whole address of its own, so no name in the path.
    let service = if parts.uri.path().starts_with("/3/device/") {
        "/api.push.apple.com"
    } else {
        ""
    };
    let mut what = format!("{} {service}{}", parts.method, parts.uri.path()).replace(" /", " ");
    if let Some(query) = body["query"].as_str() {
        let operation = query.split([' ', '(']).nth(1).unwrap();
        what = format!("{what} {operation}");
    } else if what.ends_with("/api/v1/sync") {
        let commands = body["commands"].is_string();
        what += if commands { " commands" } else { " read" };
    }
    if let Some(books) = &outside.books {
        return books.answer(&what, &parts.headers, &body).await;
    }
    if let Some(films) = &outside.films {
        return films.answer(&what, &parts.headers, &body).await;
    }
    let failing = {
        let mut failing = outside.failing.lock().unwrap();
        let next = failing.iter().position(|(name, ..)| *name == what);
        next.map(|n| failing.remove(n))
    };
    outside
        .addresses
        .lock()
        .unwrap()
        .push(parts.uri.to_string());
    outside.seen.lock().unwrap().push(Seen {
        what: what.clone(),
        version: parts.version,
        headers: parts.headers,
        body: body.clone(),
    });
    let answer = failing
        .map(|(_, status, body)| (status, body))
        .or_else(|| Some((StatusCode::OK, reply(&what, &body)?)));
    let (status, body) = answer.unwrap_or_else(|| {
        outside.unexpected.lock().unwrap().push(what);
        (StatusCode::NOT_IMPLEMENTED, Value::Null)
    });
    (status, Json(body)).into_response()
}

/// None for a request that no job should send.
fn reply(what: &str, body: &Value) -> Option<Value> {
    let done = json!({"nodes":[],"pageInfo":{"hasNextPage":false}});
    let graph = |data: Value| json!({"data":data});
    // One quarter, so one page of contributions, on any day.
    let today = chrono::Utc::now().date_naive();
    let quarter = today
        .with_day(1)
        .and_then(|day| day.with_month0(today.month0() / 3 * 3));
    let quarter = quarter.unwrap().and_time(chrono::NaiveTime::MIN).and_utc();
    Some(match what {
        "GET api.hevyapp.com/v1/workouts" => json!({"page_count":1,"workouts":[{"id":"imported",
            "title":"Train","start_time":"2026-02-01T00:00:00Z","end_time":"2026-02-01T01:00:00Z","exercises":[]}]}),
        "GET api.hevyapp.com/v1/routines" => json!({"page_count":0,"routines":[]}),
        "GET api.hevyapp.com/v1/routine_folders" => json!({"page_count":0,"routine_folders":[]}),
        "GET api.hevyapp.com/v1/body_measurements" => {
            json!({"page_count":0,"body_measurements":[]})
        }
        "GET api.hevyapp.com/v1/exercise_templates" => json!({"page_count":1,"exercise_templates":[
            {"id":"abc","title":"Squat (Barbell)","type":"weight_reps","primary_muscle_group":"quads"}]}),
        "GET api.hevyapp.com/v1/workouts/events" => json!({"page_count":1,"events":[]}),
        "POST api.hevyapp.com/v1/exercise_templates" => json!({"exercise_template":{"id":777}}),
        "POST api.hevyapp.com/v1/workouts" => json!({"workout":{"id":"created"}}),

        "POST api.todoist.com/api/v1/sync read" if body["sync_token"] == "*" => {
            json!({"sync_token":"after","full_sync":true,"user":{"id":300},
            "projects":[{"id":"in","inbox_project":true,"name":"Inbox"}],"sections":[],"labels":[],
            "items":[{"id":"t","content":"From Todoist","project_id":"in"}],"filters":[],"notes":[],"view_options":[]})
        }
        "POST api.todoist.com/api/v1/sync read" => json!({"sync_token":"after","full_sync":false}),
        "POST api.todoist.com/api/v1/sync commands" => {
            let batch: Value = serde_json::from_str(body["commands"].as_str().unwrap()).unwrap();
            // One change at a time.
            let [command] = batch.as_array()?.as_slice() else {
                return None;
            };
            let remote = format!("remote-{}", command["args"]["name"].as_str().unwrap());
            json!({"sync_status":{command["uuid"].as_str().unwrap():"ok"},
                "temp_id_mapping":{command["temp_id"].as_str().unwrap():remote}})
        }
        "GET api.todoist.com/api/v1/tasks/completed/stats" => json!({"karma":500,"goals":{}}),

        "POST api.hardcover.app/v1/graphql KamilleLibrary" => graph(json!({"user_books":[
            {"id":7,"book_id":100,"status_id":2,"privacy_setting_id":3,"date_added":"2026-01-01",
            "updated_at":"2026-01-01T00:00:00Z","book":{"id":100,"title":"From Hardcover"},"user_book_reads":[]}]})),
        "POST api.hardcover.app/v1/graphql KamilleBooksOnShelf" => graph(json!({"user_books":[]})),
        "POST api.hardcover.app/v1/graphql KamilleInsertUserBook" => {
            let book = &body["variables"]["object"]["book_id"];
            graph(
                json!({"insert_user_book":{"id":book,"user_book":{"id":book,"user_id":29,"book_id":book,
                "status_id":3,"privacy_setting_id":3,"date_added":"2026-01-02","updated_at":"2026-01-02T00:00:00Z","user_book_reads":[]}}}),
            )
        }

        "POST api.github.com/graphql KamilleViewer" => {
            graph(json!({"viewer":{"id":"node","createdAt":quarter}}))
        }
        "POST api.github.com/graphql KamilleContributions" => {
            graph(json!({"viewer":{"contributionsCollection":{
            "commitContributionsByRepository":[{"repository":{"id":"public","nameWithOwner":"user/public","isPrivate":false},
            "contributions":{"nodes":[{"occurredAt":quarter,"commitCount":2}]}}],"pullRequestReviewContributions":done}}}))
        }
        "POST api.github.com/graphql KamillePullRequests" => {
            graph(json!({"viewer":{"pullRequests":done}}))
        }
        "POST api.github.com/graphql KamilleIssues" => graph(json!({"viewer":{"issues":done}})),
        "POST api.github.com/graphql KamilleComments" => {
            graph(json!({"viewer":{"issueComments":done}}))
        }
        "GET api.github.com/user/installations" => json!({"installations":[]}),

        "POST api.prod.whoop.com/oauth/oauth2/token"
        | "POST www.strava.com/oauth/token"
        | "POST oauth2.googleapis.com/token"
        | "POST accounts.spotify.com/api/token" => {
            json!({"access_token":RENEWED,"refresh_token":ROTATED,"expires_in":3600})
        }
        "GET api.prod.whoop.com/developer/v2/cycle" => json!({"records":[{"id":1,
            "start":"2026-02-01T02:00:00Z","end":"2026-02-02T02:00:00Z","timezone_offset":"-05:00",
            "score_state":"SCORED","score":{"strain":11.25}}]}),
        "GET api.prod.whoop.com/developer/v2/activity/sleep" => {
            json!({"records":[{"cycle_id":1,"id":"sleep",
            "start":"2026-02-01T03:00:00Z","end":"2026-02-01T11:00:00Z","score_state":"SCORED"}]})
        }
        "GET api.prod.whoop.com/developer/v2/recovery" => {
            json!({"records":[{"cycle_id":1,"sleep_id":"sleep",
            "score_state":"SCORED","score":{"recovery_score":78}}]})
        }
        "GET api.prod.whoop.com/developer/v2/activity/workout" => {
            json!({"records":[{"id":"workout",
            "start":"2026-02-01T14:00:00Z","score_state":"SCORED","sport_name":"rowing"}]})
        }
        "GET api.prod.whoop.com/developer/v2/user/measurement/body" => json!({}),

        "GET www.strava.com/api/v3/athlete/activities" if body["page"] == "1" => {
            json!([{"id":19,"name":"Trail","start_date":"2026-02-01T11:45:00Z","elapsed_time":3600,"type":"Hike"}])
        }
        "GET www.strava.com/api/v3/athlete/activities" => json!([]),
        "GET www.strava.com/api/v3/activities/19" => json!({"id":19,"name":"Trail in detail",
            "start_date":"2026-02-01T11:45:00Z","elapsed_time":3600,"type":"Hike","visibility":"only_me","private":true}),

        "GET www.googleapis.com/calendar/v3/users/me/calendarList" => {
            json!({"items":[{"id":"main","primary":true,"accessRole":"owner","summary":"Main"}]})
        }
        "GET www.googleapis.com/calendar/v3/calendars/main/events" => {
            json!({"items":[{"id":"event","summary":"Dentist","start":{"date":"2026-02-01"}}]})
        }

        // For one day.
        FORECAST if body["start_date"] == body["end_date"] => json!({"utc_offset_seconds":3600,
            "daily":{"time":[body["start_date"]],"weather_code":[61],"temperature_2m_max":[12.4],
            "temperature_2m_min":[3.2],"precipitation_sum":[6.8]}}),

        "GET api.spotify.com/v1/me" => json!({"id":"listener"}),
        "GET api.spotify.com/v1/me/player/recently-played" => {
            let played = chrono::Utc::now() - chrono::Duration::minutes(1);
            json!({"items":[{"played_at":played,"track":{"id":"song","name":"Song",
                "album":{"id":"album","name":"Album"},"artists":[{"id":"artist","name":"Artist"}]}}]})
        }
        "GET api.spotify.com/v1/me/top/tracks"
        | "GET api.spotify.com/v1/me/top/artists"
        | "GET api.spotify.com/v1/me/playlists" => json!({"items":[]}),

        MAIL => json!({}),
        push if push.starts_with("POST api.push.apple.com/3/device/") => Value::Null,
        _ => return None,
    })
}

/// Note the first line of every request that is not for this machine.
pub(super) async fn trap() -> Arc<Mutex<Vec<String>>> {
    let proxy: url::Url = env::var("HTTPS_PROXY").unwrap().parse().unwrap();
    assert_eq!(proxy.host_str(), Some("127.0.0.1"));
    let listener = TcpListener::bind(("127.0.0.1", proxy.port().unwrap()))
        .await
        .unwrap();
    let caught = Arc::new(Mutex::new(vec![]));
    let log = caught.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut head = [0; 512];
            let n = socket.read(&mut head).await.unwrap_or(0);
            // Another script looks for a free port in this way. A request says something.
            if n == 0 {
                continue;
            }
            let head = String::from_utf8_lossy(&head[..n]).into_owned();
            log.lock()
                .unwrap()
                .push(head.lines().next().unwrap_or_default().into());
        }
    });
    let wrong = reqwest::get("https://control.invalid/").await;
    assert!(wrong.is_err());
    let control = "CONNECT control.invalid:443 HTTP/1.1";
    assert_eq!(std::mem::take(&mut *caught.lock().unwrap()), [control]);
    caught
}

struct NoPlans;
impl check_ins::Plans for NoPlans {
    async fn refresh(
        &self,
        _: &str,
        _: chrono::NaiveDate,
    ) -> Result<Option<(Uuid, chrono::NaiveDate)>, ()> {
        panic!("nobody has a check-in")
    }
}
struct NoFiles;
impl kamille_platform::cover_store::Covers for NoFiles {
    async fn cover(&self, _: &str) -> Option<(Value, Vec<u8>)> {
        panic!("no book has a cover")
    }
    async fn upload_cover(&self, _: &str, _: &str, _: Vec<u8>) -> Option<Value> {
        panic!("no book has a cover")
    }
}
impl files::Store for NoFiles {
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

/// Install the schedules, compare them with the list and let none of them run
/// before tomorrow. The rehearsal adds every job itself.
async fn postpone(conn: &RedisConnectionOptions) {
    schedules::install(conn, true).await.unwrap();
    let tomorrow = chrono::Utc::now().timestamp_millis() as u64 + DAY;
    let mut installed = vec![];
    for name in schedules::QUEUES {
        let queue = schedules::connect(name, conn).await.unwrap();
        for old in queue.get_job_schedulers(0, -1, true).await.unwrap() {
            let attempts = old.opts.as_ref().unwrap()["attempts"].as_u64().unwrap_or(1);
            installed.push((
                old.name.clone(),
                name,
                old.pattern.clone().unwrap(),
                attempts,
            ));
            let repeat = RepeatOptions {
                pattern: old.pattern,
                tz: old.tz,
                start_date: Some(tomorrow),
                ..Default::default()
            };
            let options = serde_json::from_value(old.opts.unwrap()).unwrap();
            let next = queue.upsert_job_scheduler(
                &old.key,
                repeat,
                Some(&old.name),
                old.data,
                Some(options),
            );
            assert!(next.await.unwrap().is_some());
        }
        queue.close().await;
    }
    installed.sort();
    let mut listed: Vec<_> = JOBS
        .iter()
        .copied()
        .filter_map(|(name, queue, schedule)| {
            let (at, attempts) = schedule?;
            Some((name.to_owned(), queue, at.to_owned(), u64::from(attempts)))
        })
        .collect();
    listed.sort();
    assert_eq!(installed, listed);
}

struct Rehearsal {
    queues: BTreeMap<&'static str, Queue>,
    /// Prepares changes and reads results. The workers have their own logins.
    owner: PgPool,
    outside: Arc<Outside>,
    known: HashSet<(String, String, JobState)>,
    ran: BTreeSet<String>,
}
impl Rehearsal {
    fn queue(&self, name: &str) -> &Queue {
        let job = JOBS.iter().find(|(job, ..)| *job == name);
        &self.queues[job.unwrap_or_else(|| panic!("{name} is not a job")).1]
    }
    async fn add(&self, name: &str, data: Value) {
        self.queue(name).add(name, data).await.unwrap();
    }
    /// The next job of this name that comes into this state, whoever added it.
    async fn next(&mut self, name: &str, state: JobState) -> Job {
        // A lost lock or lease on a slow machine is only taken over after up to a
        // minute.
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            let queue = self.queue(name);
            let jobs = queue
                .get_jobs(&["completed", "failed", "delayed"], 0, -1, true)
                .await
                .unwrap();
            let mut others = vec![];
            for job in jobs.into_iter().filter(|job| job.name() == name) {
                let now = job.get_state().await.unwrap();
                let key = (queue.name().to_owned(), job.id().to_owned(), now);
                if self.known.contains(&key) || job.repeat_job_key().is_some() {
                    continue;
                }
                if now == state {
                    if now != JobState::Delayed {
                        self.ran.insert(name.into());
                    }
                    self.known.insert(key);
                    // It may have changed since the list was read.
                    return self.queue(name).get_job(job.id()).await.unwrap().unwrap();
                }
                others.push((
                    now,
                    job.returnvalue().to_owned(),
                    job.failed_reason().to_owned(),
                ));
            }
            assert!(
                Instant::now() < deadline,
                "{name} is not {state}: {others:?}"
            );
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }
    async fn done(&mut self, name: &str) -> Value {
        let job = self.next(name, JobState::Completed).await;
        serde_json::from_str(job.returnvalue()).unwrap()
    }
    async fn failed(&mut self, name: &str) -> String {
        let job = self.next(name, JobState::Failed).await;
        job.failed_reason().to_owned()
    }
    /// Run a waiting job as if its delay had passed. The result is that delay.
    async fn hurry(&mut self, name: &str) -> u64 {
        let job = self.next(name, JobState::Delayed).await;
        if let Some(same) = &job.opts().deduplication {
            let queue = self.queue(name);
            queue
                .remove_deduplication_key(&same.id, job.id())
                .await
                .unwrap();
        }
        job.promote().await.unwrap();
        job.delay()
    }
    async fn run(&mut self, name: &str, data: Value) -> Value {
        self.add(name, data).await;
        self.done(name).await
    }
    async fn sql(&self, statement: &'static str) {
        sqlx::raw_sql(statement).execute(&self.owner).await.unwrap();
    }
    /// What the API leaves for a pump. The row of the change before this one may
    /// still be there.
    async fn note(&self, user: &str, action: &str) {
        sqlx::query("INSERT INTO public.kamille_api_effects(user_id,action,generation) VALUES($1,$2,gen_random_uuid()) ON CONFLICT(user_id,action) DO UPDATE SET generation=excluded.generation,available_at=excluded.available_at")
            .bind(user)
            .bind(action)
            .execute(&self.owner)
            .await
            .unwrap();
    }
    async fn holds(&self, condition: &str) {
        let found: bool = sqlx::query_scalar(&format!("SELECT {condition}"))
            .fetch_one(&self.owner)
            .await
            .unwrap();
        assert!(found, "{condition}");
    }

    async fn hevy(&mut self) {
        let post = "POST api.hevyapp.com/v1/workouts";
        self.outside.fail(post, StatusCode::BAD_GATEWAY, json!({}));
        let result = self.run("hevy-poll", json!({})).await;
        let synced = json!({"checked":1,"synced":1,"busy":0,"failed":0,"deferred":0});
        assert_eq!(result, synced);
        // The poll wakes the exporter, and that adds a job for each workout.
        assert_eq!(self.done("hevy-export").await, json!({"queued":1}));
        assert_eq!(self.done("hevy-export").await, json!({"attempted":1}));
        self.holds("EXISTS(SELECT FROM public.activities WHERE provider_slug='hevy' AND external_id='imported')")
            .await;
        self.holds("(SELECT status='pending' AND attempts=1 AND last_error='Hevy didn''t answer.' FROM public.hevy_workout_exports)")
            .await;
        let seen = self.outside.take();
        assert!(seen.iter().all(|s| s.headers["api-key"] == TOKEN));
        let sent: Vec<_> = seen.iter().filter(|s| s.what == post).collect();
        assert_eq!(sent.len(), 1, "an unclear answer is not sent again at once");
        let writes = names(&seen)
            .into_iter()
            .filter(|what| !what.starts_with("GET "));
        let template = "POST api.hevyapp.com/v1/exercise_templates";
        assert_eq!(writes.collect::<Vec<_>>(), [template, post]);
        let first = sent[0].body.clone();
        assert_eq!(
            first,
            json!({"workout":{"title":"Lift","description":null,"is_private":true,
            "start_time":"2026-01-02T01:00:00.000Z","end_time":"2026-01-02T01:15:00.000Z",
            "exercises":[{"exercise_template_id":"777","superset_id":null,"notes":null,"sets":[{"type":"normal",
            "weight_kg":10.0,"reps":5,"distance_meters":null,"duration_seconds":null,"custom_metric":null}]}]}})
        );

        // The retry looks for the workout before it sends it again.
        self.sql("UPDATE public.hevy_workout_exports SET next_attempt_at=now()")
            .await;
        assert_eq!(self.hurry("hevy-export").await, 30_000);
        assert_eq!(self.done("hevy-export").await, json!({"attempted":1}));
        let seen = self.outside.take();
        assert_eq!(
            names(&seen),
            ["GET api.hevyapp.com/v1/workouts/events", post]
        );
        assert_eq!(seen[1].body, first);
        self.holds("(SELECT status='sent' AND hevy_workout_id='created' AND sent_revision=revision FROM public.hevy_workout_exports)")
            .await;
    }

    async fn todoist(&mut self) {
        let read = "POST api.todoist.com/api/v1/sync read";
        let write = "POST api.todoist.com/api/v1/sync commands";
        let result = self.run("todoist-poll", json!({})).await;
        let synced = json!({"checked":1,"synced":1,"failed":0,"busy":0,"deferred":0});
        assert_eq!(result, synced);
        let seen = self.outside.take();
        let stats = "GET api.todoist.com/api/v1/tasks/completed/stats";
        assert_eq!(names(&seen), [read, write, stats]);
        self.holds(
            "EXISTS(SELECT FROM public.tasks WHERE user_id='owner' AND content='From Todoist')",
        )
        .await;
        self.holds("EXISTS(SELECT FROM public.todoist_links WHERE remote_id='remote-First')")
            .await;

        // A change that the API noted, and a service that fails once.
        self.sql("INSERT INTO public.task_projects(user_id,name,created_at,updated_at) VALUES('owner','Second',now(),now())")
            .await;
        self.outside.fail(write, StatusCode::BAD_GATEWAY, json!({}));
        self.note("owner", "todoist-push").await;
        assert_eq!(self.failed("todoist-push").await, "Todoist sync failed");
        self.holds("(SELECT count(*)=1 FROM public.integration_sync_runs r JOIN public.integration_accounts a ON a.id=r.account_id WHERE a.provider_slug='todoist' AND r.trigger='push' AND r.status='error')")
            .await;
        let seen = self.outside.take();
        assert_eq!(names(&seen), [read, write]);
        let lost = &seen[1];
        let batch: Value = serde_json::from_str(lost.body["commands"].as_str().unwrap()).unwrap();
        assert_eq!(batch.as_array().unwrap().len(), 1);
        assert_eq!(batch[0]["type"], "project_add");
        assert_eq!(batch[0]["args"]["name"], "Second");
        assert!(batch[0]["uuid"].is_string() && batch[0]["temp_id"].is_string());

        // The same commands, so that Todoist can recognize them.
        self.note("owner", "todoist-push").await;
        assert_eq!(self.done("todoist-push").await, json!({"deferred":false}));
        let seen = self.outside.take();
        assert_eq!(names(&seen), [write, read]);
        assert_eq!(seen[0].body, lost.body);
        for request in seen.iter().chain([lost]) {
            assert_eq!(request.headers["authorization"], format!("Bearer {TOKEN}"));
        }
        self.holds("EXISTS(SELECT FROM public.todoist_links WHERE remote_id='remote-Second')")
            .await;
    }

    async fn hardcover(&mut self) {
        let shelf = "POST api.hardcover.app/v1/graphql KamilleBooksOnShelf";
        let insert = "POST api.hardcover.app/v1/graphql KamilleInsertUserBook";
        let result = self.run("hardcover-poll", json!({})).await;
        let synced = json!({"checked":1,"synced":1,"failed":0,"busy":0,"deferred":0});
        assert_eq!(result, synced);
        // A new book on the shelf adds the job for its cover.
        let covers = json!({"copied":0,"failed":0,"remaining":0});
        assert_eq!(self.done("hardcover-covers").await, covers);
        let seen = self.outside.take();
        let library = "POST api.hardcover.app/v1/graphql KamilleLibrary";
        assert_eq!(names(&seen), [library, shelf, insert]);
        self.holds(
            "(SELECT count(*)=2 FROM public.reading_links WHERE user_id='owner' AND kind='entry')",
        )
        .await;

        let changed = "INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload) VALUES(gen_random_uuid(),'owner','hardcover-push','{}')";
        self.sql("INSERT INTO public.reading_entries(user_id,book_id,status,visibility,added_at,created_at,updated_at) SELECT 'owner',id,'read','private','2026-01-02',now(),now() FROM public.books WHERE hardcover_book_id=101")
            .await;
        self.outside
            .fail(insert, StatusCode::INTERNAL_SERVER_ERROR, json!({}));
        self.sql(changed).await;
        assert_eq!(self.hurry("hardcover-push").await, 15_000);
        assert_eq!(self.failed("hardcover-push").await, "Hardcover push failed");
        self.holds("(SELECT count(*)=1 FROM public.integration_sync_runs r JOIN public.integration_accounts a ON a.id=r.account_id WHERE a.provider_slug='hardcover' AND r.trigger='push' AND r.status='error')")
            .await;
        self.holds("NOT EXISTS(SELECT FROM public.reading_links WHERE remote_id='101')")
            .await;
        let lost = self.outside.take();

        // The next push looks at the shelf again before it adds the book.
        self.sql(changed).await;
        self.hurry("hardcover-push").await;
        let result = self.done("hardcover-push").await;
        let sent = json!({"requests":2,"failed":0,"sent":1,"changes":1});
        assert_eq!(result, sent);
        let again = self.outside.take();
        for seen in [&lost, &again] {
            assert_eq!(names(seen), [shelf, insert]);
            assert_eq!(seen[0].body["variables"]["bookIds"], json!([101]));
            assert_eq!(seen[1].body["variables"]["object"]["book_id"], 101);
            assert_eq!(seen[1].body["variables"]["object"]["privacy_setting_id"], 3);
            for request in seen {
                assert_eq!(request.headers["authorization"], format!("Bearer {TOKEN}"));
            }
        }
        self.holds("EXISTS(SELECT FROM public.reading_links WHERE remote_id='101')")
            .await;
    }

    async fn github(&mut self) {
        let viewer = "POST api.github.com/graphql KamilleViewer";
        let queued = json!({"checked":1,"queued":1,"busy":0,"cleaned":0});
        self.outside
            .fail(viewer, StatusCode::BAD_GATEWAY, json!({}));
        assert_eq!(self.run("github-poll", json!({})).await, queued);
        assert_eq!(self.failed("github-sync").await, "GitHub sync failed");
        self.holds("(SELECT count(*)=1 FROM public.integration_sync_runs r JOIN public.integration_accounts a ON a.id=r.account_id WHERE a.provider_slug='github' AND r.status='error')")
            .await;
        assert_eq!(names(&self.outside.take()), [viewer]);

        assert_eq!(self.run("github-poll", json!({})).await, queued);
        let result = self.done("github-sync").await;
        assert_eq!(result["complete"], true, "{result}");
        let seen = self.outside.take();
        assert_eq!(seen[0].what, viewer);
        assert_eq!(
            seen.last().unwrap().what,
            "GET api.github.com/user/installations"
        );
        for request in &seen {
            assert_eq!(request.headers["authorization"], format!("Bearer {TOKEN}"));
        }
        self.holds("(SELECT count(*)=1 AND sum(count)=2 FROM public.github_activity WHERE user_id='owner' AND kind='commit')")
            .await;
    }

    async fn push(&mut self) {
        let send = format!("POST api.push.apple.com/3/device/{ADDRESS}");
        let unavailable = json!({"reason":"ServiceUnavailable"});
        self.outside
            .fail(&send, StatusCode::SERVICE_UNAVAILABLE, unavailable);
        let before = chrono::Utc::now().timestamp_millis();
        // The function that the API calls after it saved a notification.
        notify_devices(&json!({"devices":[PHONE],"notice":NOTICE,"at":before})).await;
        // Apple asks for 15 minutes. The job waits for that long.
        let delay = self.hurry("push-alert").await;
        assert_eq!(delay, 900_000);
        assert_eq!(self.done("push-alert").await, json!({"sent":true}));
        let seen = self.outside.take();
        assert_eq!(names(&seen), [send.as_str(); 2]);
        for request in &seen {
            assert_eq!(request.version, Version::HTTP_2);
            for (name, value) in [
                ("apns-topic", "app.test"),
                ("apns-push-type", "alert"),
                ("apns-priority", "10"),
                ("apns-collapse-id", NOTICE),
            ] {
                assert_eq!(request.headers[name], value, "{name}");
            }
            let expires = (before + 2 * 60 * 60 * 1000) / 1000;
            assert_eq!(request.headers["apns-expiration"], expires.to_string());
            assert_eq!(
                request.body,
                json!({"aps":{"alert":{"title":"Friend request","body":"Friend sent you a friend request."},
                "badge":1,"sound":"default","thread-id":"friend_request"},"notificationId":NOTICE,
                "url":format!("{}/dashboard/settings/social#friend-requests", crate::origin::public())})
            );
            let bearer = request.headers["authorization"].to_str().unwrap();
            let token = bearer.strip_prefix("Bearer ").unwrap();
            assert_eq!(
                jsonwebtoken::decode_header(token).unwrap().kid.unwrap(),
                "key"
            );
        }
        assert_ne!(seen[0].headers["apns-id"], seen[1].headers["apns-id"]);

        self.note("phone", "badge").await;
        assert_eq!(self.hurry("push-badge").await, 15_000);
        assert_eq!(self.done("push-badge").await, json!({"sent":true}));
        let seen = self.outside.take();
        assert_eq!(names(&seen), [send.as_str()]);
        assert_eq!(seen[0].body, json!({"aps":{"badge":1}}));
        assert_eq!(seen[0].headers["apns-priority"], "5");

        // A phone without the app is not asked again.
        let gone =
            json!({"reason":"Unregistered","timestamp":chrono::Utc::now().timestamp_millis()});
        self.outside.fail(&send, StatusCode::GONE, gone);
        self.note("phone", "badge").await;
        self.hurry("push-badge").await;
        let removed = json!({"refused":"Unregistered","removed":true});
        assert_eq!(self.done("push-badge").await, removed);
        assert_eq!(names(&self.outside.take()), [send.as_str()]);
        self.holds("NOT EXISTS(SELECT FROM public.push_devices)")
            .await;
        self.holds("(SELECT jsonb_object_agg(kind||' '||result,count)='{\"alert ServiceUnavailable\":1,\"alert sent\":1,\"badge sent\":1,\"badge Unregistered\":1}' FROM public.push_results)")
            .await;
        let skipped = self.run("push-badge", json!({"deviceId":PHONE})).await;
        assert_eq!(skipped, json!({"skipped":"no_device"}));
    }

    /// The other jobs. Only its own handler gives a job this result or, for the
    /// imports, leaves its import in this state.
    async fn others(&mut self) {
        let none = |keys: &[&str]| -> Value { keys.iter().map(|k| (*k, 0)).collect() };
        let failed = |n: u64| json!({"checked":n,"failed":n,"synced":0,"deferred":0,"busy":0});
        let book = json!({"fetchedAt":chrono::Utc::now(),"complete":true,"books":[{"id":500,"title":"Catalogue"}]});
        let expired = [
            "verification",
            "session",
            "muse_connector_tokens",
            "oauth_authorization_codes",
            "muse_nutrition_requests",
            "muse_activity_requests",
            "muse_measurement_requests",
        ];
        // A job that ended eight days ago on the queue of an older version.
        let ended = chrono::Utc::now().timestamp_millis() - 8 * DAY as i64;
        let mut redis = self.queues[schedules::PRIMARY].connection().connection();
        let job = format!("bull:{}:left", schedules::OLD);
        let set = format!("bull:{}:completed", schedules::OLD);
        redis::pipe()
            .cmd("HSET")
            .arg(&job)
            .arg("name")
            .arg("github-sync")
            .arg("finishedOn")
            .arg(ended)
            .cmd("ZADD")
            .arg(&set)
            .arg(ended)
            .arg("left")
            .query_async::<()>(&mut redis)
            .await
            .unwrap();
        let mut rows = none(&expired);
        rows["jobHistory"] = json!({"completed":1,"failed":0});
        let mut old = none(&[
            "deleted",
            "abandonedUploads",
            "commentEmails",
            "problems",
            "routeTimings",
            "pushDevices",
            "counters",
        ]);
        old["mealPhotos"] = none(&[
            "expiredUploads",
            "orphanPhotos",
            "leftoverFiles",
            "deletedAccountFiles",
            "forgottenUploads",
        ]);
        let mut health = none(&["samples", "connections"]);
        health["done"] = json!(true);
        for (name, data, expected) in [
            // The server itself, or several features
            (
                "sync-run-prune",
                json!({}),
                none(&["deleted", "oauthClients"]),
            ),
            ("expired-row-prune", json!({}), rows),
            ("notification-prune", json!({}), old),
            (
                "idempotency-key-prune",
                json!({}),
                none(&["deleted", "taskSyncLog"]),
            ),
            (
                "storage-erasure",
                json!({}),
                none(&["moved", "notMoved", "erased", "failed", "remaining"]),
            ),
            (
                "summary-emails",
                json!({}),
                json!({"checked":1,"sent":0,"skippedEmpty":1}),
            ),
            (
                "media-catalog-warm",
                json!({}),
                json!({"hardcover":"disabled","tmdb":"disabled","covers":"idle"}),
            ),
            // music
            ("spotify-cleanup", json!({}), Value::Null),
            ("spotify-poll", json!({}), json!({"checked":1,"failed":1})),
            // connections

            // books
            (
                "hardcover-catalog",
                book,
                json!({"saved":1,"unchanged":0,"failed":0}),
            ),
            // watching
            (
                "tmdb-catalog-refresh",
                json!({}),
                none(&["deleted", "pruned", "failed", "refreshed", "blanked"]),
            ),
            // imports

            // social

            // health
            ("apple-health-erasure", json!({}), health),
            (
                "weather-finalize",
                json!({}),
                none(&["places", "fetched", "failed"]),
            ),
            ("whoop-poll", json!({}), failed(2)),
            ("google-calendar-poll", json!({}), failed(4)),
            // fitness
            ("strava-poll", json!({}), failed(3)),
            // nutrition
            (
                "check-in-notify",
                json!({}),
                none(&["checked", "refreshed", "notified", "failed"]),
            ),
            ("check-in-alert", json!({}), json!({"outcome":"dropped"})),
            ("food-pictures", json!({}), json!({"pictures":"fixture"})),
            // productivity

            // identity
        ] {
            assert_eq!(self.run(name, data).await, expected, "{name}");
        }
        self.holds("(SELECT count(*)=10 AND bool_and(r.status='error') FROM public.integration_sync_runs r JOIN public.integration_accounts a ON a.id=r.account_id WHERE a.user_id LIKE 'polled-%')")
            .await;
        self.holds("EXISTS(SELECT FROM public.books WHERE hardcover_book_id=500)")
            .await;

        for (name, user, number, table, moved) in [
            (
                "goodreads-match",
                "owner",
                21,
                "reading",
                "status='preview' AND jsonb_typeof(rows)='array'",
            ),
            ("goodreads-import", "digest", 22, "reading", "status='done'"),
            (
                "letterboxd-match",
                "owner",
                23,
                "watching",
                "status='preview'",
            ),
            (
                "letterboxd-import",
                "digest",
                24,
                "watching",
                "status='done'",
            ),
        ] {
            let import = format!("00000000-0000-4000-8000-0000000000{number}");
            let state = format!("(SELECT {moved} FROM public.{table}_imports WHERE id='{import}')");
            self.holds(&format!("NOT {state}")).await;
            let data = json!({"userId":user,"importId":import,"generation":1});
            assert_eq!(
                self.run(name, data).await,
                json!({"finished":true}),
                "{name}"
            );
            self.holds(&state).await;
        }
        assert!(self.outside.take().is_empty());
    }

    /// The day of two accounts, from the schedule's poll to the two messages.
    async fn summaries(&mut self) {
        self.sql("UPDATE public.user_preferences SET preferences=jsonb_set(preferences,'{notifications,summaries,daily}','true') WHERE user_id LIKE 'summary-%';
            INSERT INTO public.weather_locations(user_id,effective_from,name,latitude_tenths,longitude_tenths,created_at,updated_at) VALUES('summary-2','2026-01-01','Oslo',599,107,now(),now())")
            .await;
        // Nobody knows if the first message arrived.
        self.outside.fail(MAIL, StatusCode::BAD_GATEWAY, json!({}));
        let result = self.run("summary-emails", json!({})).await;
        assert_eq!(result, json!({"checked":2,"sent":1,"skippedEmpty":0}));
        let seen = self.outside.take();
        // No forecast is stored for the place of the second account.
        assert_eq!(names(&seen), [MAIL, FORECAST, MAIL]);
        let asked = &seen[1].body;
        assert_eq!(
            (&asked["latitude"], &asked["longitude"]),
            (&json!("59.9"), &json!("10.7"))
        );
        let day = "(SELECT (now() AT TIME ZONE (preferences->>'timezone'))::date FROM public.user_preferences WHERE user_id='summary-2')";
        self.holds(&format!(
            "{day}='{}'",
            asked["start_date"].as_str().unwrap()
        ))
        .await;
        let rain = "Today\nLight rain · 12° / 3° · 7 mm of rain · Oslo\n\n";
        for (message, n, weather, calories, nutrients, hours, weight) in [
            (
                &seen[0].body,
                1,
                "",
                "650",
                [40, 100, 20, 10],
                "30m",
                "71.5 kg",
            ),
            (
                &seen[2].body,
                2,
                rain,
                "1,300",
                [80, 200, 40, 20],
                "1h 0m",
                "72.5 kg",
            ),
        ] {
            assert_eq!(message["to"], format!("summary-{n}@example.invalid"));
            let subject = format!("Your Kamille day: Lift {n} · {calories} kcal yesterday");
            assert_eq!(message["subject"], subject);
            let [protein, carbs, fat, fiber] = nutrients;
            let day = format!(
                "Workouts\n- Lift {n} · Strength · {hours}\n\nNutrition\n- Calories: {calories}\n- Protein: {protein}g\n\
                 - Carbs: {carbs}g\n- Fat: {fat}g\n- Fiber: {fiber}g\n\nWeight\n{weight}\n\nOpen Kamille: "
            );
            let text = message["text"].as_str().unwrap();
            assert!(text.contains(&format!("\n\n{day}")), "{text}");
            assert_eq!(text.contains("\n\nToday\n"), n == 2, "{text}");
            // What is known of today comes before yesterday.
            assert!(
                text.contains(&format!("\n\n{weather}Yesterday · ")),
                "{text}"
            );
            let html = message["html"].as_str().unwrap();
            for part in [&format!("Lift {n}"), calories, weight] {
                assert!(html.contains(part), "{part}");
            }
            // Not the other account's day, and no other day.
            for part in [&format!("Lift {}", 3 - n), "Too early", "Too late"] {
                assert!(!html.contains(part) && !text.contains(part), "{part}");
            }
        }

        // No later job finds the place.
        self.sql("DELETE FROM public.weather_locations WHERE user_id='summary-2'")
            .await;

        // The next hour. One message was sent, and the other is never sent again.
        let result = self.run("summary-emails", json!({})).await;
        assert_eq!(result, json!({"checked":0,"sent":0,"skippedEmpty":0}));
        assert!(self.outside.take().is_empty());
    }

    /// From what the API leaves for the pump to one alert on the phone.
    async fn alerts(&mut self) {
        self.sql("INSERT INTO public.push_devices(id,user_id,session_id,token,environment) VALUES('00000000-0000-4000-8000-000000000010','phone','phone',repeat('a',64),'production');
            INSERT INTO public.activity_likes(activity_id,user_id,created_at,updated_at) VALUES('00000000-0000-4000-8000-000000000013','fan',now(),now())")
            .await;
        let liked = "INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event) VALUES('fan','phone','{\"kind\":\"likes\",\"activityId\":\"00000000-0000-4000-8000-000000000013\"}')";
        self.sql(liked).await;
        self.alert("likes", "New like", "Fan liked your workout.", "like", 2)
            .await;

        // The same like again is no news. The comment after it is, and its alert
        // comes second, as the pump keeps the order between two people.
        self.sql(liked).await;
        self.sql("INSERT INTO public.activity_comments(id,activity_id,user_id,body,created_at,updated_at) VALUES('00000000-0000-4000-8000-000000000014','00000000-0000-4000-8000-000000000013','fan','Well done',now(),now());
            INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event) VALUES('fan','phone','{\"kind\":\"comments\",\"activityId\":\"00000000-0000-4000-8000-000000000013\",\"commentId\":\"00000000-0000-4000-8000-000000000014\"}')")
            .await;
        let title = "Fan commented on your workout";
        self.alert("comments", title, "Well done", "comment", 3)
            .await;
        // No other alert waits or runs. The pump had both events.
        self.holds("NOT EXISTS(SELECT FROM public.kamille_api_social_effects)")
            .await;
        let states = [
            "waiting",
            "prioritized",
            "active",
            "delayed",
            "completed",
            "failed",
        ];
        let jobs = self.queue("push-alert").get_jobs(&states, 0, -1, true);
        let jobs = jobs.await.unwrap();
        let alerts = jobs.iter().filter(|job| job.name() == "push-alert");
        assert_eq!(alerts.count(), 3, "one of push() and two of these");
    }
    /// The next alert is this one, and the phone got it in one request.
    async fn alert(&mut self, kind: &str, title: &str, text: &str, thread: &str, badge: u8) {
        assert_eq!(self.done("push-alert").await, json!({"sent":true}));
        let seen = self.outside.take();
        let send = format!("POST api.push.apple.com/3/device/{ADDRESS}");
        assert_eq!(names(&seen), [send]);
        let notice: Uuid =
            sqlx::query_scalar("SELECT id FROM public.notifications WHERE user_id='phone' AND actor_id='fan' AND kind=$1")
                .bind(kind)
                .fetch_one(&self.owner)
                .await
                .unwrap();
        assert_eq!(
            seen[0].headers["apns-collapse-id"],
            notice.to_string().as_str()
        );
        assert_eq!(
            seen[0].body,
            json!({"aps":{"alert":{"title":title,"body":text},"badge":badge,"sound":"default","thread-id":thread},
                "notificationId":notice,
                "url":format!("{}/dashboard/fitness/workouts/00000000-0000-4000-8000-000000000013", crate::origin::public())})
        );
    }

    /// The polls that others() ran without a credential, now with one that ran out.
    async fn providers(&mut self) {
        self.sql("DELETE FROM public.integration_accounts WHERE user_id LIKE 'polled-%';
            INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
             SELECT 'synced',p,'connected',now(),now() FROM unnest(ARRAY['whoop','strava','spotify','google-calendar']) p;
            INSERT INTO public.integration_sync_state(account_id,created_at,updated_at)
             SELECT id,now(),now() FROM public.integration_accounts WHERE user_id='synced';
            INSERT INTO public.calendar_sources(account_id,user_id,google_calendar_id,name,access_role,is_primary,selected,created_at,updated_at)
             SELECT id,user_id,'main','Main','owner',true,true,now(),now() FROM public.integration_accounts WHERE user_id='synced' AND provider_slug='google-calendar'")
            .await;
        let key = crate::integration_key::Key::load().unwrap();
        let (access, access_iv) = key.seal(EXPIRED_ACCESS).unwrap();
        let (refresh, refresh_iv) = key.seal(REFRESH).unwrap();
        sqlx::query("INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv,expires_at,created_at,updated_at) SELECT id,'oauth',$1,$2,$3,$4,now()-interval '1 hour',now(),now() FROM public.integration_accounts WHERE user_id='synced'")
            .bind(access)
            .bind(access_iv)
            .bind(refresh)
            .bind(refresh_iv)
            .execute(&self.owner)
            .await
            .unwrap();
        let synced = json!({"checked":1,"failed":0,"synced":1,"deferred":0,"busy":0});
        for (name, result, token, reads, saved) in [
            (
                "whoop-poll",
                &synced,
                "POST api.prod.whoop.com/oauth/oauth2/token",
                &[
                    "GET api.prod.whoop.com/developer/v2/cycle",
                    "GET api.prod.whoop.com/developer/v2/activity/sleep",
                    "GET api.prod.whoop.com/developer/v2/recovery",
                    "GET api.prod.whoop.com/developer/v2/activity/workout",
                    "GET api.prod.whoop.com/developer/v2/user/measurement/body",
                ][..],
                "(SELECT count(*)=1 AND bool_and(user_id='synced' AND local_date='2026-02-01' AND strain=11.25 AND recovery_score=78 AND workouts#>>'{0,sportName}'='rowing') FROM public.whoop_cycles)",
            ),
            (
                "strava-poll",
                &synced,
                "POST www.strava.com/oauth/token",
                &[
                    "GET www.strava.com/api/v3/athlete/activities",
                    "GET www.strava.com/api/v3/athlete/activities",
                    "GET www.strava.com/api/v3/activities/19",
                ],
                "(SELECT count(*)=1 AND bool_and(user_id='synced' AND external_id='19' AND title='Trail in detail' AND sport='hike' AND visibility='private') FROM public.activities WHERE provider_slug='strava')",
            ),
            (
                "google-calendar-poll",
                &synced,
                "POST oauth2.googleapis.com/token",
                &[
                    "GET www.googleapis.com/calendar/v3/users/me/calendarList",
                    "GET www.googleapis.com/calendar/v3/calendars/main/events",
                ],
                "(SELECT count(*)=1 AND bool_and(user_id='synced' AND title='Dentist' AND start_date='2026-02-01') FROM public.calendar_events)",
            ),
            (
                "spotify-poll",
                &json!({"checked":1,"failed":0}),
                "POST accounts.spotify.com/api/token",
                &[
                    "GET api.spotify.com/v1/me/player/recently-played",
                    // One pair for each of three ranges of time.
                    "GET api.spotify.com/v1/me/top/tracks",
                    "GET api.spotify.com/v1/me/top/artists",
                    "GET api.spotify.com/v1/me/top/tracks",
                    "GET api.spotify.com/v1/me/top/artists",
                    "GET api.spotify.com/v1/me/top/tracks",
                    "GET api.spotify.com/v1/me/top/artists",
                    "GET api.spotify.com/v1/me/playlists",
                    "GET api.spotify.com/v1/me",
                ],
                "(SELECT count(*)=1 AND bool_and(a.user_id='synced' AND p.track_id='song') FROM public.spotify_plays p JOIN public.integration_accounts a ON a.id=p.account_id)",
            ),
        ] {
            assert_eq!(&self.run(name, json!({})).await, result, "{name}");
            let seen = self.outside.take();
            assert_eq!(seen[0].what, token);
            assert_eq!(seen[0].body["grant_type"], "refresh_token");
            assert_eq!(seen[0].body["refresh_token"], REFRESH);
            assert_eq!(names(&seen[1..]), reads);
            for request in &seen[1..] {
                let access = &request.headers["authorization"];
                assert_eq!(access, &format!("Bearer {RENEWED}"), "{}", request.what);
            }
            self.holds(saved).await;
            // The new pair is stored encrypted, each token in its own place.
            let stored: [String; 4] = sqlx::query_scalar("SELECT ARRAY[access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv] FROM public.integration_credentials c JOIN public.integration_accounts a ON a.id=c.account_id WHERE a.user_id='synced' AND a.provider_slug||'-poll'=$1 AND c.expires_at>now()")
                .bind(name)
                .fetch_one(&self.owner)
                .await
                .unwrap();
            let [access, access_iv, refresh, refresh_iv] = stored;
            let pair = (
                key.open(&access, &access_iv),
                key.open(&refresh, &refresh_iv),
            );
            assert_eq!(pair, (Some(RENEWED.into()), Some(ROTATED.into())), "{name}");
        }
        self.holds("(SELECT count(*)=4 AND bool_and(r.status='ok' AND r.trigger='scheduled') FROM public.integration_sync_runs r JOIN public.integration_accounts a ON a.id=r.account_id WHERE a.user_id='synced')")
            .await;
    }

    /// Every queue refuses a job that is not in the registry, and says so.
    async fn unknown(&mut self) {
        for (name, reason) in [
            ("kamille", "unexpected maintenance job"),
            ("kamille-media", "unexpected catalogue job"),
            ("kamille-pictures", "unexpected picture job"),
            ("kamille-push", "invalid push job"),
        ] {
            let queue = &self.queues[name];
            let job = queue.add("not-a-job", json!({})).await.unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while !job.is_failed().await.unwrap() {
                assert!(Instant::now() < deadline, "{name} took an unknown job");
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            let job = queue.get_job(job.id()).await.unwrap().unwrap();
            assert_eq!(job.failed_reason(), reason);
        }
    }
}

/// Every service of this process is from now on this one.
async fn serve(outside: Arc<Outside>) -> tokio::task::JoinHandle<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    kamille_platform::outside::stand_in_at(listener.local_addr().unwrap());
    let app = Router::new().fallback(answer).with_state(outside);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() })
}

/// Nothing is read or changed before every address is known to be disposable.
fn only_here(redis: &str, database: &str) {
    for (name, path) in [
        ("REDIS_URL", redis),
        ("KAMILLE_JOBS_DATABASE_URL", database),
        ("KAMILLE_PUSH_DATABASE_URL", database),
    ] {
        let address: url::Url = env::var(name).unwrap().parse().unwrap();
        assert_eq!(address.host_str(), Some("127.0.0.1"), "{name}");
        assert_eq!(address.path(), path, "{name}");
    }
}

#[tokio::test]
#[ignore = "isolated database, local Redis and local services only"]
async fn every_job_has_a_consumer() {
    for name in ["EMAIL_DELIVERY", "PROBLEM_ALERTS_EMAIL"] {
        assert_eq!(env::var(name).unwrap(), "off");
    }
    // This process never checked its mail settings either, so none can leave.
    assert!(!crate::identity::mail_enabled());
    let real =
        crate::identity::summary_email("a@example.invalid", "", String::new(), String::new());
    assert_eq!(real.await, Delivery::NotSent);
    only_here("/2", "/km_consumers");
    // The socket of the disposable cluster. No other server has this directory.
    assert!(env::var("PGHOST").unwrap().starts_with("/tmp/km-queue."));
    let caught = trap().await;
    let outside = Arc::new(Outside::default());
    let services = serve(outside.clone()).await;

    let conn = RedisConnectionOptions::new().url(env::var("REDIS_URL").unwrap());
    postpone(&conn).await;
    let mut queues = BTreeMap::new();
    for name in schedules::QUEUES {
        queues.insert(name, schedules::connect(name, &conn).await.unwrap());
    }
    let owner = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(PgConnectOptions::new().database("km_consumers"))
        .await
        .unwrap();

    let runtimes = [
        start(NoPlans, NoFiles).await.unwrap(),
        push::start(push::connect().await.unwrap(), true)
            .await
            .unwrap(),
        start_pictures(|_| async { Ok(json!({"pictures":"fixture"})) })
            .await
            .unwrap(),
    ];
    let mut rehearsal = Rehearsal {
        queues,
        owner,
        outside,
        known: HashSet::new(),
        ran: BTreeSet::new(),
    };
    rehearsal.others().await;
    rehearsal.summaries().await;
    rehearsal.providers().await;
    rehearsal.hevy().await;
    rehearsal.todoist().await;
    rehearsal.hardcover().await;
    rehearsal.github().await;
    rehearsal.push().await;
    rehearsal.alerts().await;

    rehearsal.unknown().await;
    // What the administrators see: each job that gave up, and for a poll how many
    // accounts did not sync.
    rehearsal
        .holds("(SELECT jsonb_object_agg(name,n)='{\"summary-emails\":1,\"todoist-push\":1,\"hardcover-push\":1,\"github-sync\":1,\"unknown\":4,\"spotify-poll\":1,\"whoop-poll\":2,\"strava-poll\":3,\"google-calendar-poll\":4}' FROM (SELECT name,sum(count) n FROM public.app_problems GROUP BY name) p)")
        .await;

    let listed = JOBS.iter().map(|(name, ..)| (*name).to_owned());
    assert_eq!(rehearsal.ran, listed.collect());
    for runtime in &runtimes {
        assert!(runtime.health().iter().all(|alive| alive()));
    }
    assert!(rehearsal.outside.take().is_empty());
    let addresses = rehearsal.outside.addresses.lock().unwrap().clone();
    assert!(addresses.len() > 30);
    for address in addresses {
        // No stored token, no client secret and no signed token of our own.
        for secret in [
            TOKEN,
            EXPIRED_ACCESS,
            REFRESH,
            RENEWED,
            ROTATED,
            "fixture",
            "eyJ",
        ] {
            assert!(!address.contains(secret), "{address}");
        }
    }
    assert_eq!(*caught.lock().unwrap(), Vec::<String>::new());
    for runtime in runtimes {
        runtime.stop().await;
    }
    services.abort();
}
