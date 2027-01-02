//! Every answer about connections, whole: how each one is, its switches, a sync by hand,
//! the history, the visit to the page of a service and the end. `connections_answers.sql`
//! has the accounts. What a disconnect removes, and what the services are asked for, is in
//! `tests/connections`, which has real workers. Here the test plays them, so that it can
//! say what comes of each request.
//!
//! Apple Health is not here, and of Google Calendar only the history.
use super::{super::ORIGIN, super::start_set_up, Answers, SECRET, Setup, Write};
use crate::{
    database,
    direct_busy::{come_back, hold, waiting},
    direct_sharing::{Person, Way},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use kamille_api::integration_key::Key;
use reqwest::{Method, RequestBuilder, Response};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration as Wait, Instant},
};
use tokio::{sync::Mutex as Turn, task::JoinHandle, time::sleep};
use uuid::Uuid;

const FULL: &str = "connections-full";
const FAILING: &str = "connections-failing";
const ENDED: &str = "connections-ended";
const OLDER: &str = "connections-older";
const FRIEND: &str = "connections-friend";
const STRANGER: &str = "connections-stranger";
const CALENDAR: &str = "connections-calendar";
const SERVICES: [&str; 7] = [
    "github",
    "hardcover",
    "hevy",
    "spotify",
    "strava",
    "todoist",
    "whoop",
];
/// The key of the server that `start` starts.
const KEY: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";

/// How the connections of a person are, on every page that shows it.
const STATES: [(Way, &str); 6] = [
    (Way::Web, "integrations/accounts"),
    (Way::App, "connections"),
    (Way::Web, "integrations/github/sharing"),
    (Way::App, "settings"),
    (Way::Web, "integrations/strava/stored"),
    (Way::App, "fitness/connections"),
];
/// What the installation offers. Everybody gets the same.
const OFFERS: [(Way, &str); 2] = [
    (Way::Web, "integrations/providers"),
    (Way::Web, "integrations/github/available"),
];
const HISTORIES: [(Way, &str); 7] = [
    (Way::Web, "integrations/sync-history"),
    (Way::Web, "integrations/sync-history?all=1&limit=50"),
    (Way::App, "connections/syncs"),
    (Way::App, "connections/syncs?include=all&limit=100"),
    (Way::App, "fitness/connections/hevy/syncs"),
    (Way::App, "fitness/connections/whoop/syncs?include=all"),
    (Way::App, "books/syncs"),
];
/// The switch for the totals of GitHub.
const SHARING: &str = "integrations/github/sharing";
/// GitHub sends a person here after they chose repositories for its app.
const SETUP: &str = "integrations/github/setup?installation_id=1&setup_action=install";
/// A sync of `connections-full`.
const RUN: &str = "integrations/sync-history?run=cc130000-0000-4000-8000-000000000001";
/// What can be asked of the history, and what not. `AFTER` is a place in it, between two
/// syncs that began at one time.
const SEARCHES: [(Way, &str); 27] = [
    (Way::Web, "integrations/sync-history?provider=strava"),
    (Way::Web, "integrations/sync-history?provider=strava&all=1"),
    (Way::Web, "integrations/sync-history?all=false&limit=1"),
    (Way::Web, RUN),
    // This one found nothing.
    (
        Way::Web,
        "integrations/sync-history?run=cc130000-0000-4000-8000-000000000003",
    ),
    (
        Way::Web,
        "integrations/sync-history?all=true&run=cc130000-0000-4000-8000-000000000003",
    ),
    (Way::Web, "integrations/sync-history?cursor=AFTER&limit=2"),
    (Way::Web, "integrations/sync-history?provider=other"),
    (Way::Web, "integrations/sync-history?run=1"),
    (Way::Web, "integrations/sync-history?limit=51"),
    (Way::Web, "integrations/sync-history?all=yes"),
    (Way::Web, "integrations/sync-history?cursor=x"),
    // One more letter does no harm.
    (Way::Web, "integrations/sync-history?cursor=AFTERx&limit=1"),
    (Way::Web, "integrations/sync-history?service=strava"),
    (Way::Web, "integrations/sync-history?limit=1&limit=2"),
    (
        Way::App,
        "connections/syncs?service=strava&include=all&limit=3",
    ),
    (Way::App, "connections/syncs?cursor=AFTER&limit=2"),
    (Way::App, "connections/syncs?limit=1&limit=5&more=yes"),
    (Way::App, "connections/syncs?service=other"),
    (Way::App, "connections/syncs?limit=101&include=none"),
    (Way::App, "connections/syncs?cursor=x"),
    // The service of the address counts.
    (
        Way::App,
        "fitness/connections/strava/syncs?service=hevy&limit=2",
    ),
    (Way::App, "fitness/connections/strava/syncs?include=none"),
    (Way::App, "fitness/connections/strava/syncs?limit=0"),
    (Way::App, "fitness/connections/strava/syncs?cursor=x"),
    (Way::App, "fitness/connections/spotify/syncs"),
    (Way::App, "books/syncs?include=all&limit=1"),
];
/// What the history says about Google Calendar, which the app does not know, and about a
/// service that nobody knows.
const CALENDARS: [(Way, &str); 7] = [
    (Way::Web, "integrations/sync-history"),
    (
        Way::Web,
        "integrations/sync-history?provider=google-calendar",
    ),
    (
        Way::Web,
        "integrations/sync-history?run=cc680000-0000-4000-8000-000000000001",
    ),
    (Way::App, "connections/syncs?include=all"),
    (Way::App, "connections/syncs?service=google-calendar"),
    (Way::App, "connections/syncs?include=all&limit=1"),
    (
        Way::Web,
        "integrations/sync-history?run=cc790000-0000-4000-8000-000000000001",
    ),
];

fn cursor(time: NaiveDateTime, id: &str) -> String {
    let time = time.format("%Y-%m-%dT%H:%M:%S%.6f");
    URL_SAFE_NO_PAD.encode(format!("{time}|{id}"))
}

/// What a page says about the place where the next one goes on, in words.
fn place(cursor: &str) -> Option<String> {
    let text = String::from_utf8(URL_SAFE_NO_PAD.decode(cursor).ok()?).ok()?;
    let (time, id) = text.split_once('|')?;
    let (time, rest) = time.split_at_checked(23)?;
    Some(format!("{time}Z and {rest} microseconds, {id}"))
}

fn prepare(body: &mut Value) {
    if let Some(next) = body.get_mut("nextCursor")
        && let Some(named) = next.as_str().and_then(place)
    {
        *next = json!(named);
    }
    let Some(fields) = body.as_object_mut() else {
        return;
    };
    // Of an answer about more than connections only this part is stored.
    let profile = ["github", "relationship", "viewerState"];
    let parts: &[&str] = if fields.contains_key("storage") {
        let github = fields["privacy"]["github"].take();
        fields.insert("github".into(), github);
        &["connections", "github"]
    } else if fields.contains_key("moviesAndTv") {
        &["github"]
    } else if fields.contains_key("viewerState") || fields.contains_key("relationship") {
        &profile
    } else {
        // The services by kind. Nothing sorts them, and the migrations made them.
        let listed = |list: &Value| list[0]["authType"].is_string();
        if !fields.is_empty() && fields.values().all(listed) {
            let mut kinds: Vec<_> = std::mem::take(fields).into_iter().collect();
            kinds.sort_by(|a, b| a.0.cmp(&b.0));
            for (_, list) in &mut kinds {
                let list = list.as_array_mut().unwrap();
                list.sort_by_key(|service| service["slug"].to_string());
                for time in list.iter_mut().flat_map(|s| {
                    let fields = s.as_object_mut().unwrap().iter_mut();
                    fields.filter(|(name, _)| ["createdAt", "updatedAt"].contains(&name.as_str()))
                }) {
                    let at: Result<DateTime<Utc>, _> = time.1.as_str().unwrap().parse();
                    *time.1 = json!(at.map(|_| "<a time>").unwrap());
                }
            }
            fields.extend(kinds);
        }
        return;
    };
    fields.retain(|name, _| parts.contains(&name.as_str()));
    // The week of a profile begins anew while the tests run, if that is on a Sunday.
    if let Some(totals) = fields.get_mut("github").and_then(Value::as_object_mut) {
        totals.retain(|name, _| !["week", "thisWeek"].contains(&name.as_str()));
    }
}

/// How a sync ends that the test finishes as a worker. `None` is one that no worker takes.
fn synced(person: &str, service: &str) -> Option<(&'static str, Value, Value)> {
    let counts = json!({"inserted":3,"updated":2,"skipped":1,"note":SECRET});
    let found = |changes: Value| json!({"v":1,"changes":changes});
    Some(match (person, service) {
        (FAILING, "github") => (
            "ok",
            counts,
            found(json!([{"kind":"contribution","added":3,"failed":2}])),
        ),
        (FAILING, "hardcover") => ("error", counts, Value::Null),
        (FAILING, "hevy") => return None,
        (FAILING, "strava") => ("ok", Value::Null, Value::Null),
        (FAILING, "whoop") => ("lost", Value::Null, Value::Null),
        (OLDER, "hevy") => (
            "ok",
            json!({"inserted":"many","updated":"12","skipped":-1}),
            found(json!([{"kind":"workout_export","sent":1,"sendFailed":1}])),
        ),
        _ => (
            "ok",
            counts,
            found(json!([{"kind":"change","added":1,"updated":2}])),
        ),
    })
}

/// What a worker answers to a disconnect.
fn unlinked(person: &str, service: &str) -> Value {
    match (person, service) {
        (FAILING, _) => json!({"result":"failed"}),
        (OLDER | FRIEND, _) => json!({"result":"missing"}),
        (_, "strava") => json!({"result":"ok","activities":4,"files":2}),
        _ => json!({"result":"ok"}),
    }
}

/// Plays the workers for these accounts, and keeps what each of them was asked for.
struct Workers {
    pool: PgPool,
    asked: Arc<Mutex<Vec<Value>>>,
    /// A worker has this while it is at work. So nobody answers while the test has it.
    turn: Arc<Turn<()>>,
    task: JoinHandle<()>,
}
impl Drop for Workers {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Workers {
    async fn start(newest: DateTime<Utc>) -> Self {
        let pool = PgPool::connect(&database("fixture", "FIXTURE_PARITY_DB_PASSWORD"))
            .await
            .unwrap();
        let (asked, turn) = (Arc::default(), Arc::<Turn<()>>::default());
        let task = tokio::spawn(work(pool.clone(), newest, Arc::clone(&asked), turn.clone()));
        Self {
            pool,
            asked,
            turn,
            task,
        }
    }
    /// Wait until every sync that somebody asked for has ended, as far as it will.
    async fn settle(&self) {
        let until = Instant::now() + Wait::from_secs(60);
        loop {
            assert!(!self.task.is_finished(), "the workers ended");
            let left: i64 = sqlx::query_scalar("SELECT count(*) FROM public.kamille_api_sync_jobs j JOIN public.integration_accounts a ON a.id=j.account_id WHERE a.user_id LIKE 'connections-%' AND (a.user_id,a.provider_slug)<>($1,'hevy')")
                .bind(FAILING)
                .fetch_one(&self.pool)
                .await
                .unwrap();
            if left == 0 {
                return;
            }
            assert!(Instant::now() < until, "{left} syncs are left");
            sleep(Wait::from_millis(20)).await;
        }
    }
    /// Until somebody waits for the answer to a disconnect.
    async fn is_asked(&self, person: &str) {
        let until = Instant::now() + Wait::from_secs(20);
        while !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id=$1 AND outcome IS NULL)")
            .bind(person)
            .fetch_one(&self.pool)
            .await
            .unwrap()
        {
            assert!(Instant::now() < until, "nobody asked");
            sleep(Wait::from_millis(20)).await;
        }
    }
    /// Store what the workers were asked for since the last time.
    fn report(&self, answers: &mut Answers<'_>) {
        let mut asked = std::mem::take(&mut *self.asked.lock().unwrap());
        asked.sort_by_key(Value::to_string);
        asked.iter_mut().for_each(|one| answers.names.replace(one));
        answers.found.push(json!({"workers were asked for":asked}));
    }
    /// The operator turns services off, takes some away, and gives them all back.
    async fn offer(&self, off: &[&str], gone: &[&str]) {
        sqlx::query("UPDATE public.integration_providers SET enabled=slug<>ALL($1),deleted_at=CASE WHEN slug=ANY($2) THEN now() END WHERE slug=ANY($3)")
            .bind(off)
            .bind(gone)
            .bind(SERVICES)
            .execute(&self.pool)
            .await
            .unwrap();
    }
}

/// A change of a connection: its id, the person, the service, what to do, and for a new
/// connection the code of the service, encrypted.
type Change = (Uuid, String, String, String, Option<String>, Option<String>);

async fn work(
    pool: PgPool,
    newest: DateTime<Utc>,
    asked: Arc<Mutex<Vec<Value>>>,
    turn: Arc<Turn<()>>,
) {
    let key = Key::parse(KEY).unwrap();
    let mut seen = HashSet::new();
    let mut minute = 10;
    loop {
        sleep(Wait::from_millis(20)).await;
        let _at_work = turn.lock().await;
        let syncs: Vec<(Uuid, Uuid, String, String, String)> = sqlx::query_as("SELECT j.account_id,j.generation,a.user_id,a.provider_slug,j.reason FROM public.kamille_api_sync_jobs j JOIN public.integration_accounts a ON a.id=j.account_id WHERE a.user_id LIKE 'connections-%' ORDER BY j.requested_at")
            .fetch_all(&pool)
            .await
            .unwrap();
        for (account, generation, person, service, reason) in syncs {
            if seen.insert(generation) {
                let mut asked = asked.lock().unwrap();
                asked.push(json!(format!("{person} {service} sync, {reason}")));
            }
            let Some((status, stats, summary)) = synced(&person, &service) else {
                continue;
            };
            if status == "lost" {
                sqlx::query("UPDATE public.integration_accounts SET status='error' WHERE id=$1")
                    .bind(account)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            // Every sync has a time of its own, later than all in the fixture.
            minute += 1;
            let began = (newest + Duration::minutes(minute)).naive_utc();
            let status = if status == "lost" { "error" } else { status };
            // A worker that starts first ends the run that was interrupted.
            sqlx::query("UPDATE public.integration_sync_runs SET status='error',error='Sync interrupted',finished_at=$2,updated_at=$2 WHERE account_id=$1 AND status='running' AND started_at<(now() AT TIME ZONE 'UTC')-interval '15 minutes'")
                .bind(account)
                .bind(began)
                .execute(&pool)
                .await
                .unwrap();
            sqlx::query("WITH job AS (DELETE FROM public.kamille_api_sync_jobs WHERE account_id=$1 RETURNING account_id) INSERT INTO public.integration_sync_runs(account_id,started_at,finished_at,status,trigger,error,stats,summary,created_at,updated_at) SELECT account_id,$2,CASE WHEN $3<>'running' THEN $2+interval '1 minute' END,$3,$4,$5,$6,$7,now(),now() FROM job")
                .bind(account)
                .bind(began)
                .bind(status)
                .bind(reason)
                .bind((status == "error").then_some(SECRET))
                .bind((!stats.is_null()).then_some(stats))
                .bind((!summary.is_null()).then_some(summary))
                .execute(&pool)
                .await
                .unwrap();
        }
        let changes: Vec<Change> = sqlx::query_as("SELECT id,user_id,provider,operation,cipher,nonce FROM public.kamille_api_provider_jobs WHERE user_id LIKE 'connections-%' AND outcome IS NULL AND provider<>'hevy'")
            .fetch_all(&pool)
            .await
            .unwrap();
        for (id, person, service, operation, cipher, nonce) in changes {
            let mut told = format!("{person} {service} {operation}");
            let answer = match cipher.zip(nonce) {
                Some((cipher, nonce)) => {
                    let mut packet: Value =
                        serde_json::from_str(&key.open(&cipher, &nonce).unwrap()).unwrap();
                    // When the person began to wait, which is never the same.
                    assert!(packet["asked"].take().is_i64());
                    let data = &packet["data"];
                    let expected = json!({"user":person,"id":id,"provider":service,
                        "operation":operation,"asked":null,"data":{"code":data["code"],"verifier":data["verifier"]}});
                    assert_eq!(packet, expected);
                    let (code, verifier) = (data["code"].as_str(), data["verifier"].as_str());
                    told += &format!(", code {}", code.unwrap());
                    if verifier != Some("") {
                        assert_eq!(verifier.unwrap().len(), 43);
                        told += " and a verifier";
                    }
                    // The code says what the service answers.
                    json!({"result":code})
                }
                None => unlinked(&person, &service),
            };
            asked.lock().unwrap().push(json!(told));
            sqlx::query("UPDATE public.kamille_api_provider_jobs SET outcome=$2 WHERE id=$1")
                .bind(id)
                .bind(answer)
                .execute(&pool)
                .await
                .unwrap();
        }
    }
}

/// The visit to the page of a service, where a person allows the connection.
struct Visit {
    service: &'static str,
    /// What the address and the cookies have in them. It differs in every visit.
    secrets: Vec<(String, String)>,
    state: String,
    /// The cookies of Kamille about this visit, by their names.
    cookies: BTreeMap<String, String>,
}
impl Visit {
    /// Store an answer that leads somewhere else, with every cookie it sets.
    async fn store(
        answers: &mut Answers<'_>,
        name: String,
        response: Response,
        secrets: &[(String, String)],
    ) {
        let status = response.status().as_u16();
        let mut headers = Map::new();
        for (name, value) in response.headers() {
            let mut value = value.to_str().unwrap().to_owned();
            for (secret, word) in secrets {
                value = value.replace(secret, word);
            }
            match name.as_str() {
                "date" | "content-length" => {}
                "set-cookie" => {
                    let list = headers.entry("set-cookie").or_insert_with(|| json!([]));
                    list.as_array_mut().unwrap().push(json!(value));
                }
                other => {
                    headers.insert(other.to_owned(), json!(value));
                }
            }
        }
        headers.sort_keys();
        assert_eq!(response.text().await.unwrap(), "", "{name}");
        answers
            .found
            .push(json!({"request":name,"status":status,"headers":headers}));
    }

    async fn start(answers: &mut Answers<'_>, person: &Person<'_>, service: &'static str) -> Self {
        Self::start_from(answers, person, service, None).await
    }
    async fn start_from(
        answers: &mut Answers<'_>,
        person: &Person<'_>,
        service: &'static str,
        site: Option<&str>,
    ) -> Self {
        let path = format!("integrations/{service}/connect");
        let mut request = person.get(Way::Web, &path);
        let mut name = format!("{} GET /api/{path}", person.id);
        if let Some(site) = site {
            request = request.header("sec-fetch-site", site);
            name += &format!(" ({site})");
        }
        let response = request.send().await.unwrap();
        let page = url::Url::parse(response.headers()["location"].to_str().unwrap()).unwrap();
        let query: BTreeMap<String, String> = page.query_pairs().into_owned().collect();
        let mut cookies = BTreeMap::new();
        for cookie in response.headers().get_all("set-cookie") {
            let (name, value) = cookie.to_str().unwrap().split_once('=').unwrap();
            let value = value.split(';').next().unwrap();
            cookies.insert(name.to_owned(), value.to_owned());
        }
        let state = query["state"].clone();
        let mut secrets = vec![(
            state.clone(),
            format!("<state of {} characters>", state.len()),
        )];
        if let Some(challenge) = query.get("code_challenge") {
            let verifier = &cookies[&format!("{service}_oauth_verifier")];
            let digest = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier));
            assert_eq!(*challenge, digest);
            secrets.push((verifier.clone(), "<verifier>".into()));
            secrets.push((digest, "<its digest>".into()));
        }
        Self::store(answers, name, response, &secrets).await;
        Self {
            service,
            secrets,
            state,
            cookies,
        }
    }
    /// The browser comes back with this query, in which `STATE` is what Kamille sent.
    async fn finish(&self, answers: &mut Answers<'_>, person: &Person<'_>, query: &str) {
        let path = format!("integrations/{}/callback?{query}", self.service);
        let name = format!("{} GET /api/{path}", person.id);
        let request = person.get(Way::Web, &path.replace("STATE", &self.state));
        let request = self.with_cookies(request);
        let response = request.send().await.unwrap();
        Self::store(answers, name, response, &self.secrets).await;
    }
    /// `get` has the cookie of the session in a header of its own. The server reads both.
    fn with_cookies(&self, request: RequestBuilder) -> RequestBuilder {
        let cookies = self.cookies.iter().map(|(name, v)| format!("{name}={v}"));
        request.header("cookie", cookies.collect::<Vec<_>>().join("; "))
    }
}

/// Go through the history page by page, as somebody who scrolls.
async fn pages(answers: &mut Answers<'_>, person: &Person<'_>, way: Way, path: &str) {
    let mut next = String::new();
    for number in 1.. {
        assert!(number < 30, "{path} does not end");
        let request = || person.get(way, &format!("{path}{next}"));
        let name = format!(
            "{} GET {} page {number}",
            person.id,
            Answers::url(way, path)
        );
        answers.add(name, request()).await;
        let page: Value = request().send().await.unwrap().json().await.unwrap();
        match page["nextCursor"].as_str() {
            Some(cursor) => next = format!("&cursor={cursor}"),
            None => return,
        }
    }
}

/// What the installation offers a person, also as the first page of the website has it.
async fn offers(answers: &mut Answers<'_>, person: &Person<'_>) {
    for (way, path) in OFFERS {
        let name = format!("{} GET {}", person.id, Answers::url(way, path));
        answers.add(name, person.get(way, path)).await;
    }
    // Its cookies and the account are about the sign-in.
    let page = person.get(Way::Web, "dashboard/bootstrap").send().await;
    let page: Value = page.unwrap().json().await.unwrap();
    answers
        .found
        .push(json!({"offered to":person.id,"services":page["availableProviders"]}));
}

/// What others see of a connection: the totals of GitHub on a profile, if they may.
async fn profiles(answers: &mut Answers<'_>, people: &[&Person<'_>]) {
    for owner in [FULL, FAILING] {
        for person in people {
            for (way, path) in [
                (Way::Web, format!("social/profile/{owner}")),
                (Way::App, format!("profiles/{owner}")),
            ] {
                let name = format!("{} GET {}", person.id, Answers::url(way, &path));
                answers.add(name, person.get(way, &path)).await;
            }
        }
        let url = format!("/api/social/profile/{owner}");
        let request = answers.client.get(format!("{}{url}", super::URL));
        answers.add(format!("nobody GET {url}"), request).await;
    }
}

/// The switches of Hevy and GitHub, each from the website and from the app.
fn switches() -> Vec<Write> {
    let github = |sent| {
        let path = "integrations/github/sharing";
        (Way::Web, Method::POST, path, None, sent)
    };
    let hevy = |sent| {
        let path = "integrations/hevy/settings";
        (Way::Web, Method::PATCH, path, None, sent)
    };
    let app = |path, key, sent| (Way::App, Method::PATCH, path, Some(key), sent);
    let (first, second) = (
        "cc000000-0000-4000-8000-000000000001",
        "cc000000-0000-4000-8000-000000000002",
    );
    vec![
        github(json!({"enabled":false})),
        github(json!({"enabled":"no"})),
        github(json!({"shareTotals":true})),
        hevy(json!({"sendWorkouts":false})),
        hevy(json!({"sendWorkouts":1})),
        app(
            "fitness/preferences",
            first,
            json!({"sendWorkoutsToHevy":true}),
        ),
        // A repeated request changes nothing any more.
        hevy(json!({"sendWorkouts":false})),
        app(
            "fitness/preferences",
            first,
            json!({"sendWorkoutsToHevy":true}),
        ),
        app(
            "settings/privacy",
            second,
            json!({"github":{"shareTotals":true}}),
        ),
    ]
}

/// Every address that ends a connection.
const ENDS: [(Way, &str); 20] = [
    (Way::Web, "integrations/disconnect/github"),
    (Way::Web, "integrations/disconnect/hardcover"),
    (Way::Web, "integrations/disconnect/strava"),
    (Way::Web, "integrations/disconnect/todoist"),
    (Way::Web, "integrations/disconnect/whoop"),
    (Way::Web, "integrations/whoop/disconnect"),
    (Way::Web, "integrations/disconnect/other"),
    (Way::App, "connections/github"),
    (Way::App, "connections/hardcover"),
    (Way::App, "connections/todoist"),
    (Way::App, "connections/strava"),
    (Way::App, "connections/other"),
    (Way::App, "fitness/connections/strava"),
    (Way::App, "fitness/connections/whoop"),
    (Way::App, "fitness/connections/github"),
    // These two end here, without a worker.
    (Way::Web, "integrations/disconnect/hevy"),
    (Way::Web, "integrations/disconnect/spotify"),
    (Way::Web, "integrations/spotify/disconnect"),
    (Way::App, "connections/spotify"),
    (Way::App, "fitness/connections/hevy"),
];

/// The time of the newest sync, from which the fixture counts every other.
async fn newest(full: &Person<'_>) -> DateTime<Utc> {
    let response = full.get(Way::App, "connections/syncs?limit=1").send().await;
    let syncs: Value = response.unwrap().json().await.unwrap();
    syncs["items"][0]["startedAt"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// Where a service sends the browser: after the person allowed the connection, and in
/// every other case. `STATE` is what Kamille sent, and the code says what the worker answers.
fn ways_back(service: &str) -> (&'static str, Vec<String>) {
    let allowed = match service {
        "hardcover" => "code=ok&state=STATE&iss=https://api.hardcover.app",
        "strava" => "code=ok&state=STATE&scope=read,activity:read_all",
        _ => "code=ok&state=STATE",
    };
    let other = |code: &str| allowed.replace("code=ok", code);
    let mut ways = vec![
        other("error=access_denied"),
        // The worker may know more reasons than this version has words for.
        other("code=surprise"),
        other("code=failed"),
    ];
    match service {
        "github" => ways.push(other("code=install")),
        "hardcover" => {
            ways.push("code=ok&state=STATE".into());
            ways.push(allowed.replace("api.", "other."));
        }
        "spotify" => ways.push(other("code=spotify-access")),
        "strava" => {
            ways.push(other("code=strava-in-use"));
            ways.push("code=ok&state=STATE&scope=read".into());
            ways.push("code=ok&state=STATE".into());
        }
        // What is wrong with the address itself is the same for all.
        "whoop" => {
            ways.push("state=STATE".into());
            ways.push("code=ok&code=ok&state=STATE".into());
            ways.push("code=o%0Ak&state=STATE".into());
            ways.push("code=ok&state=STATE&state=STATE".into());
            ways.push("code=ok&state=other".into());
            ways.push("code=ok".into());
            ways.push(format!("code={}&state=STATE", "x".repeat(2049)));
        }
        _ => {}
    }
    (allowed, ways)
}

/// The ids of the fixture. It makes them from the person, the service and a number, which
/// is 0 for the connection and more for a sync. They stay as they are.
fn ids() -> &'static str {
    let services = (1..=4).flat_map(|person| (1..=7).map(move |service| (person, service)));
    let ids = services
        .chain([(6, 8), (7, 5), (7, 8), (7, 9)])
        .flat_map(|(person, service)| {
            (0..=24).map(move |n| format!("cc{person}{service}0000-0000-4000-8000-{n:012}"))
        });
    ids.collect::<Vec<_>>().join(" ").leak()
}

struct Test<'a> {
    answers: Answers<'a>,
    workers: Workers,
    /// Full, failing, ended, older and friend.
    everybody: &'a [&'a Person<'a>],
    full: &'a Person<'a>,
    failing: &'a Person<'a>,
    ended: &'a Person<'a>,
    older: &'a Person<'a>,
    friend: &'a Person<'a>,
    stranger: &'a Person<'a>,
    /// Somebody who may use Google Calendar, and the stranger, who may not.
    calendars: &'a [&'a Person<'a>],
    /// A place in the history between two syncs of Strava that began at one time.
    tie: String,
}
impl<'a> Test<'a> {
    fn step(&mut self, name: &str) {
        self.answers.found.push(json!({"step":name}));
    }
    async fn reads(&mut self, people: &'a [&'a Person<'a>], reads: &[(Way, &str)]) {
        let tie = &self.tie;
        self.answers.people = people;
        self.answers
            .reads(reads, |path| path.replace("AFTER", tie))
            .await;
    }
    /// A request without a key, by each of these people.
    async fn send(
        &mut self,
        people: &[&Person<'_>],
        way: Way,
        method: Method,
        path: &str,
        sent: Value,
    ) {
        for person in people {
            let mut name = format!("{} {method} {}", person.id, Answers::url(way, path));
            if !sent.is_null() {
                name += &format!(" {sent}");
            }
            let request = person.send(way, method.clone(), path, sent.clone());
            self.answers.add(name, request).await;
            self.workers.settle().await;
        }
    }
    async fn post(&mut self, people: &[&Person<'_>], way: Way, paths: &[&str]) {
        for path in paths {
            self.send(people, way, Method::POST, path, Value::Null)
                .await;
        }
    }

    async fn every_connection(&mut self) {
        self.step("How every connection is");
        self.reads(self.everybody, &STATES).await;
        offers(&mut self.answers, self.full).await;
        self.reads(self.everybody, &HISTORIES).await;
        self.reads(&self.everybody[..1], &SEARCHES).await;
        for (person, way, path) in [
            (
                self.full,
                Way::Web,
                "integrations/sync-history?all=1&limit=7",
            ),
            (self.full, Way::App, "connections/syncs?limit=3"),
            (self.older, Way::Web, "integrations/sync-history?limit=2"),
            (
                self.older,
                Way::App,
                "fitness/connections/strava/syncs?limit=2",
            ),
        ] {
            pages(&mut self.answers, person, way, path).await;
        }
    }

    async fn what_others_see(&mut self) {
        self.step("What others see");
        for person in [self.friend, self.stranger] {
            for (way, path) in [
                (Way::Web, RUN),
                (Way::Web, "integrations/sync-history?cursor=AFTER"),
                (Way::App, "connections/syncs?cursor=AFTER"),
            ] {
                let name = format!("{} GET {}", person.id, Answers::url(way, path));
                let request = person.get(way, &path.replace("AFTER", &self.tie));
                self.answers.add(name, request).await;
            }
        }
        let visitors = [self.full, self.failing, self.friend, self.stranger];
        profiles(&mut self.answers, &visitors).await;
    }

    async fn calendars(&mut self) {
        self.step("The history of Google Calendar");
        self.reads(self.calendars, &CALENDARS).await;
    }

    /// What a disconnect of Strava erases and when Spotify can sync again come from other
    /// features. Here one of them cannot be read, and everything else can.
    async fn without_another_feature(&mut self, auth: &PgPool) {
        self.step("The workouts cannot be read, and then what Kamille keeps of Spotify");
        let reads = [STATES[1], STATES[5]];
        let held = hold(auth, &["activities"]).await;
        self.reads(&self.everybody[..1], &reads).await;
        held.rollback().await.unwrap();
        // What Kamille keeps of Spotify comes over the connections for changes. Five
        // changes wait for these keys and have them all.
        let writer = PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
            .await
            .unwrap();
        let keys: [Uuid; 5] = std::array::from_fn(|_| Uuid::new_v4());
        let mut held = writer.begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('api-v1-key:'||$1||':'||k)::bigint) FROM unnest($2) k")
            .bind(FULL)
            .bind(keys.map(|key| key.to_string()))
            .execute(&mut *held)
            .await
            .unwrap();
        let changes = keys.map(|key| {
            let sent = json!({"id":key,"date":"2026-03-04","time":"06:00","volumeMl":250});
            let request = self
                .full
                .send(Way::App, Method::POST, "nutrition/water", sent);
            let mut request = request.build().unwrap();
            let key = key.to_string().parse().unwrap();
            request.headers_mut().insert("idempotency-key", key);
            let client = self.answers.client.clone();
            tokio::spawn(async move { client.execute(request).await.unwrap() })
        });
        waiting(&writer, 5, &changes[0]).await;
        self.reads(&self.everybody[..1], &reads).await;
        for change in changes {
            come_back(change.await.unwrap()).await;
        }
        held.rollback().await.unwrap();
    }

    async fn switches(&mut self) {
        self.step("The switches");
        self.answers.people = self.everybody;
        self.answers.writes(&switches()).await;
        self.reads(self.everybody, &STATES[..1]).await;
        self.reads(self.everybody, &STATES[2..4]).await;
        for enabled in [false, true] {
            let sent = json!({"enabled":enabled});
            self.send(&[self.full], Way::Web, Method::POST, SHARING, sent)
                .await;
            profiles(&mut self.answers, &[self.full, self.friend]).await;
        }
    }

    async fn syncs(&mut self) {
        self.step("A sync by hand");
        let all = |before: &str| SERVICES.map(|service| format!("{before}/{service}/sync"));
        let (web, app) = (all("integrations"), all("connections"));
        let some = [self.full, self.ended, self.friend];
        for path in &web {
            self.post(&some, Way::Web, &[path]).await;
        }
        // No worker comes for the first of these, and the second goes on. The app gets
        // an answer after seven seconds, so both wait at once.
        let slow = ["connections/hevy/sync", "connections/spotify/sync"];
        let waiting = slow.map(|path| {
            let request = self.failing.send(Way::App, Method::POST, path, Value::Null);
            tokio::spawn(request.send())
        });
        for (path, reply) in slow.iter().zip(waiting) {
            let name = format!("{FAILING} POST {}", Answers::url(Way::App, path));
            let reply = reply.await.unwrap().unwrap();
            self.answers.store(name, reply).await;
        }
        for path in &app {
            let without = [self.ended, self.friend];
            self.post(&without, Way::App, &[path]).await;
            if !slow.contains(&path.as_str()) {
                self.post(&[self.failing], Way::App, &[path]).await;
            }
        }
        let paths = [
            "fitness/connections/hevy/sync",
            "fitness/connections/strava/sync",
            "fitness/connections/whoop/sync",
            "fitness/connections/spotify/sync",
            "books/sync",
            "music/sync",
            // Each was read a moment ago.
            "connections/hevy/sync",
            "books/sync",
        ];
        let some = [self.older, self.ended, self.friend];
        self.post(&some, Way::App, &paths).await;
        self.post(&[self.friend], Way::App, &["connections/other/sync"])
            .await;
        self.workers.report(&mut self.answers);
        self.send(self.everybody, Way::Web, Method::GET, SETUP, Value::Null)
            .await;
        self.workers.report(&mut self.answers);
        self.reads(self.everybody, &STATES[..2]).await;
        self.reads(self.everybody, &HISTORIES[..1]).await;
    }

    async fn new_connections(&mut self) {
        self.step("A new connection");
        let (answers, friend) = (&mut self.answers, self.friend);
        for service in ["github", "hardcover", "spotify", "strava", "whoop"] {
            let (allowed, others) = ways_back(service);
            let visit = Visit::start(answers, friend, service).await;
            visit.finish(answers, friend, allowed).await;
            // The same address again, as after a reload.
            visit.finish(answers, friend, allowed).await;
            for query in others {
                let visit = Visit::start(answers, friend, service).await;
                visit.finish(answers, friend, &query).await;
            }
        }
        let visit = Visit::start(answers, friend, "github").await;
        let (allowed, _) = ways_back("github");
        visit.finish(answers, self.stranger, allowed).await;
        let mut visit = Visit::start(answers, friend, "hardcover").await;
        visit.cookies.remove("hardcover_oauth_verifier");
        let (allowed, _) = ways_back("hardcover");
        visit.finish(answers, friend, allowed).await;
        // A link that somebody else began, opened in a browser with a visit of its own,
        // and in one without any.
        let (allowed, _) = ways_back("strava");
        let mut visit = Visit::start(answers, friend, "strava").await;
        let own = visit
            .cookies
            .insert("strava_oauth_state".into(), "other".into());
        assert_eq!(own.as_ref(), Some(&visit.state));
        visit.finish(answers, friend, allowed).await;
        visit.cookies.clear();
        visit.finish(answers, friend, allowed).await;
        for site in ["same-origin", "cross-site"] {
            Visit::start_from(answers, friend, "strava", Some(site)).await;
        }
        self.workers.report(&mut self.answers);
    }

    /// Hevy has no page to visit. The person gives a key.
    async fn keys(&mut self) {
        self.step("A key of Hevy");
        let full = [self.full];
        // More than ten in ten minutes are refused.
        for (way, method, path) in [
            (Way::Web, Method::POST, "integrations/hevy/connect"),
            (Way::App, Method::PUT, "fitness/connections/hevy"),
        ] {
            // What Hevy answers is what follows `synthetic-`.
            for key in [
                " synthetic-ok ",
                "synthetic-invalid",
                "synthetic-unreachable",
                &"x".repeat(201),
            ] {
                self.send(&full, way, method.clone(), path, json!({"apiKey":key}))
                    .await;
            }
            self.send(&full, way, method, path, json!({"key":"synthetic-ok"}))
                .await;
        }
        for service in ["whoop", "spotify"] {
            let path = format!("fitness/connections/{service}");
            let sent = json!({"apiKey":"synthetic-ok"});
            self.send(&full, Way::App, Method::PUT, &path, sent).await;
        }
        // What these two would do was never written.
        for (path, sent) in [
            ("integrations/connect/strava", Value::Null),
            ("integrations/connect/strava", json!({"settings":1})),
            ("integrations/connect/other", Value::Null),
            ("integrations/settings/strava", json!({"settings":{}})),
            ("integrations/settings/strava", json!({})),
            ("integrations/settings/other", json!({"settings":{}})),
        ] {
            self.send(&full, Way::Web, Method::POST, path, sent).await;
        }
    }

    async fn switched_off(&mut self, some: &'a [&'a Person<'a>]) {
        self.step("GitHub, Spotify and Strava are off, and Whoop is gone");
        let off = ["github", "spotify", "strava"];
        self.workers.offer(&off, &["whoop"]).await;
        self.reads(some, &STATES).await;
        offers(&mut self.answers, self.full).await;
        self.reads(&some[..1], &HISTORIES[..1]).await;
        for (way, method, path) in [
            (Way::Web, Method::GET, "integrations/strava/connect"),
            (
                Way::Web,
                Method::GET,
                "integrations/strava/callback?state=x",
            ),
            (Way::Web, Method::GET, "integrations/whoop/connect"),
            (Way::Web, Method::POST, "integrations/strava/sync"),
            (Way::Web, Method::POST, "integrations/whoop/sync"),
            (Way::Web, Method::POST, "integrations/connect/strava"),
            (Way::Web, Method::POST, "integrations/github/sync"),
            (Way::App, Method::POST, "connections/strava/sync"),
            (Way::App, Method::POST, "connections/whoop/sync"),
            // A connection can still end. For a service that is gone one address knows
            // it, and the other does not.
            (Way::Web, Method::POST, "integrations/disconnect/strava"),
            (Way::Web, Method::POST, "integrations/disconnect/whoop"),
            (Way::Web, Method::POST, "integrations/whoop/disconnect"),
            (Way::App, Method::DELETE, "fitness/connections/whoop"),
            (Way::App, Method::DELETE, "connections/github"),
        ] {
            self.send(&[self.full], way, method, path, Value::Null)
                .await;
        }
        for enabled in [false, true] {
            let sent = json!({"enabled":enabled});
            self.send(&[self.full], Way::Web, Method::POST, SHARING, sent)
                .await;
        }
        self.workers.report(&mut self.answers);
        self.workers.offer(&[], &[]).await;
    }

    /// Most of these say only that something failed, and not that a second try helps.
    /// `src/public/busy_reads.rs` lists them.
    async fn busy(&mut self, auth: &PgPool) {
        self.step("The database is busy");
        let accounts = ["integration_accounts", "integration_sync_runs"];
        let reads = [
            (Way::Web, "integrations/accounts"),
            (Way::Web, "integrations/providers"),
            (Way::Web, "integrations/github/available"),
            (Way::Web, "integrations/github/sharing"),
            (Way::Web, "integrations/strava/stored"),
            (Way::Web, "integrations/sync-history"),
            (Way::Web, "integrations/strava/connect"),
            (Way::App, "connections"),
            (Way::App, "connections/syncs"),
            (Way::App, "fitness/connections"),
            (Way::App, "fitness/connections/whoop/syncs"),
            (Way::App, "books/syncs"),
            (Way::App, "settings"),
        ];
        let reads = reads.map(|(way, path)| (way, Method::GET, path, Value::Null));
        let changes = [
            (
                Way::Web,
                Method::POST,
                "integrations/strava/sync",
                Value::Null,
            ),
            (
                Way::Web,
                Method::POST,
                "integrations/disconnect/strava",
                Value::Null,
            ),
            (Way::Web, Method::POST, SHARING, json!({"enabled":false})),
            (
                Way::Web,
                Method::PATCH,
                "integrations/hevy/settings",
                json!({"sendWorkouts":false}),
            ),
            (Way::Web, Method::GET, SETUP, Value::Null),
            (
                Way::App,
                Method::POST,
                "connections/strava/sync",
                Value::Null,
            ),
            (Way::App, Method::DELETE, "connections/github", Value::Null),
            (Way::App, Method::DELETE, "connections/spotify", Value::Null),
            (
                Way::App,
                Method::DELETE,
                "fitness/connections/hevy",
                Value::Null,
            ),
            (
                Way::App,
                Method::DELETE,
                "fitness/connections/strava",
                Value::Null,
            ),
        ];
        // The changes come to these tables only if they can read the services.
        let more = ["integration_providers", "activities"];
        for (tables, requests) in [
            ([&accounts[..], &more].concat(), &reads[..]),
            (accounts.to_vec(), &changes),
        ] {
            let held = hold(auth, &tables).await;
            let sent: Vec<_> = requests
                .iter()
                .map(|(way, method, path, sent)| {
                    let request = self.full.send(*way, method.clone(), path, sent.clone());
                    let url = Answers::url(*way, path);
                    (
                        format!("{FULL} {method} {url}"),
                        tokio::spawn(request.send()),
                    )
                })
                .collect();
            for (name, reply) in sent {
                let reply = reply.await.unwrap().unwrap();
                self.answers.store(name, reply).await;
            }
            held.rollback().await.unwrap();
        }
        // Nothing was saved.
        self.workers.report(&mut self.answers);
        self.reads(&self.everybody[..1], &STATES[..3]).await;
    }

    async fn another_installation(&mut self) {
        self.step("Todoist is set up, and GitHub and Hardcover are not");
        self.reads(self.everybody, &STATES[1..2]).await;
        offers(&mut self.answers, self.full).await;
        let visit = Visit::start(&mut self.answers, self.friend, "todoist").await;
        let (allowed, _) = ways_back("todoist");
        visit.finish(&mut self.answers, self.friend, allowed).await;
        for path in [
            "integrations/github/connect",
            "integrations/hardcover/connect",
            SETUP,
        ] {
            self.send(&[self.full], Way::Web, Method::GET, path, Value::Null)
                .await;
        }
        let paths = ["integrations/todoist/sync", "integrations/github/sync"];
        self.post(&[self.full, self.ended], Way::Web, &paths).await;
        let paths = [
            "connections/todoist/sync",
            "connections/github/sync",
            "books/sync",
        ];
        self.post(&[self.older, self.ended], Way::App, &paths).await;
        self.workers.report(&mut self.answers);
    }

    async fn ends(&mut self) {
        self.step("The end of every connection");
        let method = |way| match way {
            Way::Web => Method::POST,
            Way::App => Method::DELETE,
        };
        let people = [self.full, self.failing, self.older, self.friend];
        for (way, path) in ENDS {
            self.send(&people, way, method(way), path, Value::Null)
                .await;
        }
        self.workers.report(&mut self.answers);
        // One at a time: nobody answers the first, and the others are refused.
        let turn = self.workers.turn.clone();
        let away = turn.lock().await;
        let [web, app] = [ENDS[0], ENDS[7]];
        let first = self.full.send(web.0, method(web.0), web.1, Value::Null);
        let first = tokio::spawn(first.send());
        self.workers.is_asked(FULL).await;
        for (way, path) in [web, app] {
            let request = self.full.send(way, method(way), path, Value::Null);
            let url = Answers::url(way, path);
            let name = format!("{FULL} {} {url} meanwhile", method(way));
            self.answers.add(name, request).await;
        }
        drop(away);
        assert_eq!(first.await.unwrap().unwrap().status(), 200);
        self.workers.report(&mut self.answers);
        self.reads(self.everybody, &STATES[..2]).await;
        self.reads(&self.everybody[..1], &HISTORIES[..1]).await;
    }

    async fn without_a_sign_in(&mut self) {
        self.step("Without a sign-in");
        for (method, path) in [
            (Method::POST, "integrations/strava/sync"),
            (Method::POST, "integrations/disconnect/strava"),
            (Method::POST, "integrations/hevy/connect"),
            (Method::PATCH, "integrations/hevy/settings"),
            (Method::POST, "integrations/github/sharing"),
            (Method::GET, "integrations/strava/connect"),
            (Method::GET, "integrations/strava/callback?code=ok"),
            (Method::GET, "integrations/github/setup"),
            (Method::POST, "v1/connections/strava/sync"),
            (Method::DELETE, "v1/connections/github"),
            (Method::DELETE, "v1/fitness/connections/strava"),
            (Method::PUT, "v1/fitness/connections/hevy"),
            (Method::POST, "v1/books/sync"),
        ] {
            let url = format!("{}/api/{path}", super::URL);
            let request = self.answers.client.request(method.clone(), url);
            let name = format!("nobody {method} /api/{path}");
            self.answers
                .add(name, request.header("origin", ORIGIN))
                .await;
        }
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let Setup {
        client,
        auth,
        _server: server,
    } = Setup::new().await;
    let sign_in = |id, number| Person::sign_in(&client, &auth, id, number);
    let full = sign_in(FULL, 1).await;
    let failing = sign_in(FAILING, 2).await;
    let ended = sign_in(ENDED, 3).await;
    let older = sign_in(OLDER, 4).await;
    let friend = sign_in(FRIEND, 5).await;
    let stranger = sign_in(STRANGER, 6).await;
    let calendar = sign_in(CALENDAR, 7).await;
    let calendars = [&calendar, &stranger];
    let everybody = [&full, &failing, &ended, &older, &friend];
    let some = [&full, &ended, &friend];
    let newest = newest(&full).await;
    let workers = Workers::start(newest).await;
    let mut test = Test {
        answers: Answers::new(&client, &everybody, newest, ids(), prepare),
        workers,
        everybody: &everybody,
        full: &full,
        failing: &failing,
        ended: &ended,
        older: &older,
        friend: &friend,
        stranger: &stranger,
        calendars: &calendars,
        tie: cursor(
            (newest - Duration::minutes(5)).naive_utc(),
            "cc150000-0000-4000-8000-000000000002",
        ),
    };
    // Each step goes on with what the ones before left.
    test.every_connection().await;
    test.what_others_see().await;
    test.calendars().await;
    test.without_another_feature(&auth).await;
    test.switches().await;
    test.syncs().await;
    test.new_connections().await;
    test.keys().await;
    test.switched_off(&some).await;
    test.busy(&auth).await;
    drop(server);
    let login = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let settings = [
        ("TODOIST_CLIENT_ID", "synthetic-id"),
        ("GITHUB_APP_SLUG", ""),
        ("HARDCOVER_CLIENT_ID", ""),
    ];
    let _server = start_set_up(&client, &login, &settings).await;
    test.another_installation().await;
    test.ends().await;
    test.without_a_sign_in().await;
    test.answers
        .compare("connections", include_str!("connections_answers.json"));
}
