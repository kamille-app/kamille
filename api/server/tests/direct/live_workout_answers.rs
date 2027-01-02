//! Every answer about the workout that is going on, whole, on the website and in the app: how
//! it begins, what two devices save, how it ends, and what happens when two requests come at
//! once. `live_workout_answers.sql` has the accounts.
use super::{
    Answers, Setup,
    fitness::{BEGAN, IDS, fill, id, prepare},
};
use crate::{
    database,
    direct_busy::waiting,
    direct_sharing::{Person, Way, body},
};
use chrono::{DateTime, NaiveDateTime, SecondsFormat, TimeDelta, Utc};
use reqwest::{Method, RequestBuilder};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::sync::OnceLock;
use tokio::task::JoinHandle;

/// Times that a request has and that are not long ago, with the name of each.
static TIMES: OnceLock<Vec<(String, &str)>> = OnceLock::new();

/// The website's workouts of the fixture began then.
const NOON: &str = "2026-02-27 12:00:00";

fn named(body: &mut Value) {
    let times = TIMES.get().unwrap();
    match body {
        Value::String(text) => {
            // The database leaves out the zeros at the end of a second, and the zone.
            let at = |text: &str| {
                let text = text.trim_end_matches('Z');
                NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f").ok()
            };
            let this = at(text);
            let same = times
                .iter()
                .find(|(time, _)| this.is_some() && at(time) == this);
            if let Some((_, name)) = same {
                *text = format!("<{name}>");
            }
        }
        Value::Array(items) => items.iter_mut().for_each(named),
        Value::Object(fields) => {
            in_order(fields);
            fields.values_mut().for_each(named);
        }
        _ => {}
    }
    prepare(body);
}

/// The website gets the history of each exercise under its key, which has no order. Here it
/// has that of the exercises.
fn in_order(workout: &mut Map<String, Value>) {
    for name in ["bests", "previous"] {
        let Some(Value::Object(all)) = workout.get(name) else {
            continue;
        };
        let keys = workout["document"]["exercises"].as_array().unwrap().iter();
        let keys = keys.map(|exercise| exercise["key"].as_str().unwrap());
        let list: Vec<_> = keys.map(|key| json!({"key":key,"is":all[key]})).collect();
        assert_eq!(list.len(), all.len(), "{name}");
        workout.insert(name.into(), json!(list));
    }
}

fn time(name: &str) -> &'static str {
    let times = TIMES.get().unwrap();
    &times.iter().find(|(_, other)| *other == name).unwrap().0
}

/// What the website knows of a set: how it was done, and when.
fn tick(set: &mut Value, kg: Option<&str>, reps: Option<u32>, at: &str) {
    set["weightKg"] = json!(kg);
    set["reps"] = json!(reps);
    set["completed"] = json!(true);
    set["completedAt"] = json!(at);
}

fn set(key: &str) -> Value {
    let none = json!({"weightKg":null,"reps":null,"durationSec":null,"distanceM":null});
    let mut set = none.clone();
    set["key"] = json!(key);
    set["setType"] = Value::Null;
    set["completed"] = json!(false);
    set["completedAt"] = Value::Null;
    set["plan"] = none;
    set
}

/// The same as the app has it.
fn app_set(key: &str) -> Value {
    let none = json!({"weightKg":null,"reps":null,"durationSeconds":null,"distanceMeters":null});
    let mut set = none.clone();
    set["key"] = json!(key);
    set["kind"] = json!("working");
    set["completed"] = json!(false);
    set["completedAt"] = Value::Null;
    set["planned"] = none;
    set
}

/// What two requests at once have in common.
#[derive(PartialEq)]
enum Both {
    /// Each begins a workout, and nobody knows which one is first.
    Begin,
    /// The same key. They take turns in the program, so only one waits in the database.
    Key,
    /// They change the workout that goes on. The second waits behind the first.
    Change,
}

struct Live<'a> {
    answers: Answers<'a>,
    auth: &'a PgPool,
    writer: PgPool,
    keys: u32,
    /// The rows that are stored already.
    seen: Vec<Value>,
}
impl Live<'_> {
    fn number(person: &Person<'_>) -> usize {
        let all = [
            "live-full",
            "live-friend",
            "live-empty",
            "live-old",
            "live-broken",
        ];
        1 + all.iter().position(|id| *id == person.id).unwrap()
    }

    /// The name of a request, and the request with a new key. `NOW` is the workout that goes on.
    async fn request(
        &mut self,
        person: &Person<'_>,
        way: Way,
        method: Method,
        path: &str,
        sent: Value,
    ) -> RequestBuilder {
        self.keys += 1;
        self.with_key(person, way, method, path, sent, self.keys)
            .await
    }

    async fn with_key(
        &self,
        person: &Person<'_>,
        way: Way,
        method: Method,
        path: &str,
        sent: Value,
        key: u32,
    ) -> RequestBuilder {
        let n = Self::number(person);
        let mut path = fill(n, path);
        if path.contains("NOW") {
            let now = self.now(person, Way::Web).await;
            path = path.replace("NOW", now["id"].as_str().unwrap());
        }
        let sent = serde_json::from_str(&fill(n, &sent.to_string())).unwrap();
        let (client, request) = person.send(way, method, &path, sent).build_split();
        let mut request = request.unwrap();
        request.headers_mut().remove("idempotency-key");
        if matches!(way, Way::App) {
            let key = id("KEY", key).parse().unwrap();
            request.headers_mut().insert("idempotency-key", key);
        }
        RequestBuilder::from_parts(client, request)
    }

    async fn send(
        &mut self,
        person: &Person<'_>,
        way: Way,
        method: Method,
        path: &str,
        sent: Value,
        told: &str,
    ) {
        let name = format!("{} {method} {} {told}", person.id, Answers::url(way, path));
        let request = self.request(person, way, method, path, sent).await;
        self.answers.add(name.trim_end().to_owned(), request).await;
    }

    async fn read(&mut self, person: &Person<'_>, way: Way, path: &str, told: &str) {
        self.send(person, way, Method::GET, path, Value::Null, told)
            .await;
    }

    /// The workout as one of the two shows it. This is not stored.
    async fn now(&self, person: &Person<'_>, way: Way) -> Value {
        match way {
            Way::Web => body(person.get(way, "fitness/live"), 200).await,
            Way::App => body(person.get(way, "fitness/live-workout"), 200).await["workout"].take(),
        }
    }

    async fn began(&self, person: &Person<'_>, at: &str) {
        let query = sqlx::query("SELECT live_test.began($1,$2)");
        query
            .bind(person.id)
            .bind(at)
            .execute(self.auth)
            .await
            .unwrap();
    }

    async fn rows(&mut self, person: &Person<'_>, after: &str) {
        let rows = sqlx::query_scalar::<_, Value>("SELECT live_test.rows($1)");
        let mut rows = rows.bind(person.id).fetch_one(self.auth).await.unwrap();
        for rows in rows.as_object_mut().unwrap().values_mut() {
            if let Some(rows) = rows.as_array_mut() {
                rows.retain(|row| !self.seen.contains(row));
                self.seen.extend(rows.clone());
            }
        }
        named(&mut rows);
        self.answers.names.replace(&mut rows);
        let name = format!("{} has after {after}", person.id);
        self.answers.found.push(json!({"request":name,"body":rows}));
    }

    /// A workout of the website that began at noon, with one set done.
    async fn begin(&mut self, person: &Person<'_>) {
        let request = self
            .request(
                person,
                Way::Web,
                Method::POST,
                "fitness/live",
                json!({"routineId":"ROUTINE601"}),
            )
            .await;
        body(request, 201).await;
        self.began(person, NOON).await;
        let mut first = self.now(person, Way::Web).await;
        tick(
            &mut first["document"]["exercises"][0]["sets"][0],
            Some("20"),
            Some(10),
            "2026-02-27T12:05:00.000Z",
        );
        let request = self
            .request(
                person,
                Way::Web,
                Method::PATCH,
                "fitness/live/NOW",
                saved(&first, "device-first"),
            )
            .await;
        body(request, 200).await;
    }

    /// Two requests that come while a lock keeps both from a change.
    async fn at_once(
        &mut self,
        person: &Person<'_>,
        told: [&str; 2],
        requests: [RequestBuilder; 2],
        both: Both,
    ) {
        let mut held = self.auth.begin().await.unwrap();
        let hold = sqlx::query("SELECT live_test.hold($1,$2)")
            .bind(person.id)
            .bind(both == Both::Change);
        hold.execute(&mut *held).await.unwrap();
        let mut replies: Vec<JoinHandle<_>> = vec![];
        for request in requests {
            replies.push(tokio::spawn(async { request.send().await.unwrap() }));
            let waits = if both == Both::Key { 1 } else { replies.len() };
            waiting(&self.writer, waits as i64, &replies[0]).await;
        }
        held.rollback().await.unwrap();
        let mut answers = vec![];
        for (reply, told) in replies.into_iter().zip(told) {
            answers.push((reply.await.unwrap(), told));
        }
        if both == Both::Begin {
            answers.sort_by_key(|(reply, _)| reply.status());
        }
        for (reply, which) in answers {
            let name = format!(
                "{} {which}, one of two at once: {} and {}",
                person.id, told[0], told[1]
            );
            self.answers.store(name, reply).await;
        }
        self.rows(person, &format!("{} and {}", told[0], told[1]))
            .await;
    }
}

/// What the website sends to save a workout that it has read.
fn saved(workout: &Value, device: &str) -> Value {
    json!({"title":workout["title"],"notes":workout["notes"],"version":workout["version"],
        "clientId":device,"document":workout["document"]})
}

/// Everything on the website, by one person after the other.
async fn on_the_website(live: &mut Live<'_>, full: &Person<'_>, friend: &Person<'_>) {
    let (web, app) = (Way::Web, Way::App);
    for routine in ["ROUTINE604", "ROUTINE611", "ROUTINE603", "one"] {
        let sent = json!({"routineId":routine});
        live.send(full, web, Method::POST, "fitness/live", sent, routine)
            .await;
    }
    for (person, routine) in [
        (full, "ROUTINE601"),
        (full, "ROUTINE601"),
        (full, "ROUTINE611"),
        (friend, ""),
    ] {
        let sent = json!({"routineId":routine});
        live.send(person, web, Method::POST, "fitness/live", sent, routine)
            .await;
    }
    for person in [full, friend] {
        for (way, path) in [
            (web, "fitness/live"),
            (web, "fitness/live/NOW"),
            (app, "fitness/live-workout"),
        ] {
            live.read(person, way, path, "after it began").await;
        }
    }
    let of_full = format!(
        "fitness/live/{}",
        live.now(full, web).await["id"].as_str().unwrap()
    );
    let request = friend.get(web, &of_full);
    live.answers
        .add("live-friend GET the workout of live-full".into(), request)
        .await;
    live.rows(full, "it began").await;

    // Two devices know the first version. The first saves twice, as after an answer that got lost.
    live.began(full, NOON).await;
    let first = live.now(full, web).await;
    let of_app = live.now(full, app).await;
    let mut one = first.clone();
    one["title"] = json!(" One ");
    one["document"]["exercises"][0]["restSeconds"] = Value::Null;
    tick(
        &mut one["document"]["exercises"][0]["sets"][0],
        Some("20.5"),
        Some(10),
        "2026-02-27T12:05:00.000Z",
    );
    let one = saved(&one, "device-one");
    for told in ["from the first device", "from the first device again"] {
        live.send(
            full,
            web,
            Method::PATCH,
            "fitness/live/NOW",
            one.clone(),
            told,
        )
        .await;
    }
    // The second has done other sets, has an exercise more and one less, and a rest.
    let mut two = first.clone();
    two["title"] = json!("Two");
    two["notes"] = json!("From the second");
    let doc = &mut two["document"];
    doc["defaultRestSec"] = json!(60);
    doc["rest"] = json!({"endsAt":"2026-02-27T12:12:00.000Z","durationSec":120});
    tick(
        &mut doc["exercises"][0]["sets"][0],
        Some("99"),
        Some(9),
        "2026-02-27T12:06:00.000Z",
    );
    tick(
        &mut doc["exercises"][0]["sets"][1],
        Some("62.5"),
        Some(8),
        "2026-02-27T12:07:00.000Z",
    );
    let mut more = set("two-more");
    tick(&mut more, None, Some(3), "2026-02-27T12:08:00.000Z");
    doc["exercises"][0]["sets"]
        .as_array_mut()
        .unwrap()
        .push(more);
    let mut carry = json!({"key":"two-carry","exerciseId":id("EXERCISE", 605),"name":"Full Carry",
        "trackingType":"short_distance_weight","restSeconds":30,"sets":[set("carry-one"),set("carry-two")]});
    tick(
        &mut carry["sets"][1],
        Some("32"),
        None,
        "2026-02-27T12:20:00.000Z",
    );
    carry["sets"][1]["distanceM"] = json!(40);
    doc["exercises"].as_array_mut().unwrap().remove(2);
    doc["exercises"].as_array_mut().unwrap().push(carry);
    let two = saved(&two, "device-two");
    for told in ["from the second device", "from the second device again"] {
        live.send(
            full,
            web,
            Method::PATCH,
            "fitness/live/NOW",
            two.clone(),
            told,
        )
        .await;
    }
    // The app knows the first version too.
    let mut three = of_app;
    three["title"] = json!("Three");
    three["exercises"][1]["sets"][0]["completed"] = json!(true);
    three["exercises"][1]["sets"][0]["durationSeconds"] = json!(50);
    three["exercises"][1]["sets"][0]["completedAt"] = json!("2026-02-27T12:25:00.000Z");
    live.send(
        full,
        app,
        Method::PUT,
        "fitness/live-workout/NOW",
        three,
        "from the app, which has the first version",
    )
    .await;
    for (way, path) in [(web, "fitness/live"), (app, "fitness/live-workout")] {
        live.read(full, way, path, "after three devices").await;
    }
    live.rows(full, "three devices").await;

    let good = saved(&live.now(full, web).await, "device-one");
    let with = |more: Value| {
        let mut sent = good.clone();
        for (name, value) in more.as_object().unwrap() {
            *sent.pointer_mut(name).unwrap() = value.clone();
        }
        sent
    };
    for (told, sent) in [
        ("without a version", with(json!({"/version":0}))),
        ("without a device", with(json!({"/clientId":"short"}))),
        ("without a title", with(json!({"/title":"  "}))),
        ("with a number as notes", with(json!({"/notes":5}))),
        ("without exercises", with(json!({"/document":{}}))),
        (
            "with too much weight",
            with(json!({"/document/exercises/0/sets/0/weightKg":"1001"})),
        ),
        (
            "with one key twice",
            with(json!({"/document/exercises/1/key":good["document"]["exercises"][0]["key"]})),
        ),
        (
            "with an exercise of nobody",
            with(json!({"/document/exercises/0/exerciseId":"one"})),
        ),
        (
            "with a very long title",
            with(json!({"/title":"x".repeat(256_000)})),
        ),
    ] {
        live.send(full, web, Method::PATCH, "fitness/live/NOW", sent, told)
            .await;
    }
    for path in ["fitness/live/LIVE601", "fitness/live/one"] {
        live.send(full, web, Method::PATCH, path, good.clone(), "")
            .await;
        live.read(full, web, path, "").await;
        live.send(full, web, Method::DELETE, path, Value::Null, "")
            .await;
    }

    let end = |more: Value| {
        let mut sent = good.clone();
        let fields = sent.as_object_mut().unwrap();
        fields.insert("timeZone".into(), json!("America/New_York"));
        fields.insert("visibility".into(), json!("followers"));
        fields.insert("activityId".into(), json!("RESERVED"));
        fields.extend(more.as_object().unwrap().clone());
        sent
    };
    let reserved = live.now(full, web).await["activityId"]
        .as_str()
        .unwrap()
        .to_owned();
    let activity = |mut sent: Value| {
        if sent["activityId"] == "RESERVED" {
            sent["activityId"] = json!(reserved);
        }
        sent
    };
    for (told, sent) in [
        ("without a zone", end(json!({"timeZone":""}))),
        (
            "with another workout",
            end(json!({"activityId":"WORKOUT601"})),
        ),
        (
            "with the first version",
            end(json!({"version":1,"clientId":"device-four"})),
        ),
    ] {
        live.send(
            full,
            web,
            Method::POST,
            "fitness/live/NOW/finish",
            activity(sent),
            told,
        )
        .await;
    }
    let good = saved(&live.now(full, web).await, "device-one");
    let end = |more: Value| {
        let mut sent = good.clone();
        let fields = sent.as_object_mut().unwrap();
        fields.extend(
            json!({"timeZone":"America/New_York","visibility":"followers","activityId":reserved})
                .as_object()
                .unwrap()
                .clone(),
        );
        fields.extend(more.as_object().unwrap().clone());
        sent
    };
    let nothing = json!({"exercises":[],"rest":null,"notice":null,"defaultRestSec":null});
    let path = format!(
        "fitness/live/{}",
        live.now(full, web).await["id"].as_str().unwrap()
    );
    for (told, sent) in [
        ("without a set", end(json!({"document":nothing}))),
        ("long after the last set", end(json!({}))),
        ("at the last set", end(json!({"endChoice":"last-set"}))),
        (
            "at the last set again",
            end(json!({"endChoice":"last-set"})),
        ),
        (
            "with another workout that is over",
            end(json!({"activityId":id("WORKOUT", 601)})),
        ),
        (
            "with a workout of nobody",
            end(json!({"activityId":id("WORKOUT", 699)})),
        ),
    ] {
        let request = live
            .request(full, web, Method::POST, &format!("{path}/finish"), sent)
            .await;
        live.answers
            .add(
                format!("live-full POST /api/fitness/live/NOW/finish {told}"),
                request,
            )
            .await;
    }
    for (method, sent) in [
        (Method::GET, Value::Null),
        (Method::PATCH, good),
        (Method::DELETE, Value::Null),
    ] {
        let request = live.request(full, web, method.clone(), &path, sent).await;
        live.answers
            .add(
                format!("live-full {method} /api/fitness/live/NOW when it is over"),
                request,
            )
            .await;
    }
    live.read(full, web, "fitness/live", "when it is over")
        .await;
    live.read(full, app, "fitness/live-workout", "when it is over")
        .await;
    let request = full.get(web, &format!("fitness/workouts/{reserved}"));
    live.answers
        .add(
            "live-full GET /api/fitness/workouts/RESERVED".into(),
            request,
        )
        .await;
    live.rows(full, "it is over").await;

    // Two exercises of this plan are gone, and get new ones of their own. What began more than
    // two days ago is two days long.
    live.send(
        full,
        web,
        Method::POST,
        "fitness/live",
        json!({"routineId":"ROUTINE602"}),
        "ROUTINE602",
    )
    .await;
    live.rows(full, "a plan with two exercises that are gone")
        .await;
    live.send(
        full,
        web,
        Method::DELETE,
        "fitness/live/NOW",
        Value::Null,
        "",
    )
    .await;
    live.send(
        full,
        web,
        Method::POST,
        "fitness/live",
        json!({"routineId":"ROUTINE605"}),
        "ROUTINE605",
    )
    .await;
    live.send(
        full,
        web,
        Method::DELETE,
        "fitness/live/NOW",
        Value::Null,
        "",
    )
    .await;
    live.began(friend, NOON).await;
    let mut last = live.now(friend, web).await;
    let mut press = json!({"key":"press","exerciseId":id("EXERCISE", 611),"name":"Any name","trackingType":"weight_reps","restSeconds":null,"sets":[set("one")]});
    tick(
        &mut press["sets"][0],
        Some("30"),
        Some(5),
        time("half an hour ago"),
    );
    last["document"]["exercises"] = json!([press]);
    let mut sent = saved(&last, "device-one");
    let fields = sent.as_object_mut().unwrap();
    fields.extend(
        json!({"timeZone":"Europe/Oslo","visibility":"public","activityId":last["activityId"]})
            .as_object()
            .unwrap()
            .clone(),
    );
    let mut of_full = sent.clone();
    of_full["document"]["exercises"][0]["exerciseId"] = json!(id("EXERCISE", 601));
    live.send(
        friend,
        web,
        Method::POST,
        "fitness/live/NOW/finish",
        of_full,
        "with an exercise of live-full",
    )
    .await;
    live.send(
        friend,
        web,
        Method::POST,
        "fitness/live/NOW/finish",
        sent,
        "now",
    )
    .await;
    live.rows(friend, "it is over").await;
}

/// Two devices that did more than fits into one exercise, and a third with more than fits
/// into a workout.
async fn too_much(live: &mut Live<'_>, empty: &Person<'_>) {
    let web = Way::Web;
    let start = json!({"routineId":""});
    live.send(empty, web, Method::POST, "fitness/live", start, "")
        .await;
    live.began(empty, NOON).await;
    let first = live.now(empty, web).await;
    let with = |device: &str, exercises: usize, sets: usize| {
        let squat = |n: usize| {
            let done = (0..sets).map(|m| {
                let mut set = set(&format!("{device}-{n}-{m}"));
                tick(&mut set, Some("100"), Some(5), "2026-02-27T12:05:00.000Z");
                set
            });
            let key = if n == 0 {
                "squat".into()
            } else {
                format!("{device}-{n}")
            };
            json!({"key":key,"exerciseId":id("EXERCISE", 621),"name":"Live Test Squat","trackingType":"weight_reps",
                "restSeconds":null,"sets":done.collect::<Vec<_>>()})
        };
        let mut sent = saved(&first, device);
        sent["document"]["exercises"] = (0..exercises).map(squat).collect();
        sent
    };
    for (told, sent) in [
        ("with 16 sets", with("device-a", 1, 16)),
        ("with 16 others", with("device-b", 1, 16)),
        ("with 40 more exercises", with("device-c", 40, 1)),
    ] {
        live.send(empty, web, Method::PATCH, "fitness/live/NOW", sent, told)
            .await;
    }
    live.send(
        empty,
        web,
        Method::DELETE,
        "fitness/live/NOW",
        Value::Null,
        "",
    )
    .await;
}

/// Everything in the app. The phone says when a workout began and when it ended.
async fn in_the_app(
    live: &mut Live<'_>,
    friend: &Person<'_>,
    empty: &Person<'_>,
    old: &Person<'_>,
    broken: &Person<'_>,
) {
    let app = Way::App;
    let path = "fitness/live-workout";
    let began = time("an hour ago");
    let start = |more: Value| {
        let mut sent = json!({"id":"OWN61","startedAt":began,"routineId":"ROUTINE611"});
        sent.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        sent
    };
    for (told, sent) in [
        ("with a wrong id", start(json!({"id":"one"}))),
        ("without a time", start(json!({"startedAt":"soon"}))),
        (
            "three days ago",
            start(json!({"startedAt":time("three days ago")})),
        ),
        (
            "with a routine of live-full",
            start(json!({"routineId":"ROUTINE601"})),
        ),
        ("with a wrong routine", start(json!({"routineId":"one"}))),
        (
            "with the id of another workout",
            start(json!({"id":"LIVE601"})),
        ),
    ] {
        live.send(friend, app, Method::POST, path, sent, told).await;
    }
    live.keys += 1;
    let key = live.keys;
    for (told, sent) in [
        ("", start(json!({}))),
        ("with the same key", start(json!({}))),
        (
            "with the same key and another id",
            start(json!({"id":"OWN62"})),
        ),
    ] {
        let request = live
            .with_key(friend, app, Method::POST, path, sent, key)
            .await;
        live.answers
            .add(
                format!("live-friend POST /api/v1/{path} {told}")
                    .trim_end()
                    .into(),
                request,
            )
            .await;
    }
    live.send(
        friend,
        app,
        Method::POST,
        path,
        start(json!({"id":"OWN62"})),
        "while one goes on",
    )
    .await;
    live.rows(friend, "it began in the app").await;

    let first = live.now(friend, app).await;
    let of_web = live.now(friend, Way::Web).await;
    let mut one = first.clone();
    one["title"] = json!(" One ");
    one["notes"] = json!("Of one");
    one["notice"] = json!("Of one");
    let done = json!({"completed":true,"completedAt":"2026-02-27T12:05:00.000Z","weightKg":30.005,"reps":5});
    let set = one["exercises"][0]["sets"][0].as_object_mut().unwrap();
    set.extend(done.as_object().unwrap().clone());
    let now = "fitness/live-workout/NOW";
    live.keys += 1;
    let key = live.keys;
    for told in ["from the first device", "from the first device again"] {
        let request = live
            .with_key(friend, app, Method::PUT, now, one.clone(), key)
            .await;
        live.answers
            .add(format!("live-friend PUT /api/v1/{now} {told}"), request)
            .await;
    }
    // The second says another thing about the same set, and has one more and a rest.
    let mut two = first;
    two["title"] = json!("Two");
    two["defaultRestSeconds"] = json!(75);
    two["rest"] = json!({"startedAt":null,"endsAt":"2026-02-27T12:12:00.000Z","durationSeconds":120,"exerciseKey":null});
    let set = two["exercises"][0]["sets"][0].as_object_mut().unwrap();
    set.extend(done.as_object().unwrap().clone());
    set.insert("reps".into(), json!(6));
    let mut more = app_set("more");
    more.as_object_mut()
        .unwrap()
        .extend(done.as_object().unwrap().clone());
    two["exercises"][0]["sets"]
        .as_array_mut()
        .unwrap()
        .push(more);
    live.send(friend, app, Method::PUT, now, two, "from the second device")
        .await;
    let mut three = saved(&of_web, "device-three");
    three["document"]["exercises"] = json!([]);
    live.send(
        friend,
        Way::Web,
        Method::PATCH,
        "fitness/live/NOW",
        three,
        "from the website, which has the first version",
    )
    .await;
    live.read(friend, app, path, "after three devices").await;
    live.rows(friend, "three devices of the app").await;

    let good = live.now(friend, app).await;
    let with = |more: Value| {
        let mut sent = good.clone();
        for (name, value) in more.as_object().unwrap() {
            *sent.pointer_mut(name).unwrap() = value.clone();
        }
        sent
    };
    for (told, sent) in [
        ("without a version", with(json!({"/version":0}))),
        ("without a title", with(json!({"/title":""}))),
        (
            "with an exercise of live-full",
            with(json!({"/exercises/0/exerciseId":id("EXERCISE", 601)})),
        ),
        (
            "with a set of an unknown kind",
            with(json!({"/exercises/0/sets/0/kind":"good"})),
        ),
    ] {
        live.send(friend, app, Method::PUT, now, sent, told).await;
    }
    for path in ["fitness/live-workout/LIVE601", "fitness/live-workout/one"] {
        live.send(friend, app, Method::PUT, path, good.clone(), "")
            .await;
        live.send(friend, app, Method::DELETE, path, Value::Null, "")
            .await;
    }
    let end = |more: Value| {
        let mut sent = good.clone();
        let fields = sent.as_object_mut().unwrap();
        fields.extend(
            json!({"endedAt":time("half an hour ago"),"visibility":"friends"})
                .as_object()
                .unwrap()
                .clone(),
        );
        fields.extend(more.as_object().unwrap().clone());
        sent
    };
    for (told, sent) in [
        ("with the first version", end(json!({"version":1}))),
        (
            "before it began",
            end(json!({"endedAt":time("three days ago")})),
        ),
        ("in an hour", end(json!({"endedAt":time("in an hour")}))),
        ("for everyone", end(json!({"visibility":"everyone"}))),
        ("without a set", end(json!({"exercises":[]}))),
    ] {
        live.send(
            friend,
            app,
            Method::POST,
            "fitness/live-workout/NOW/finish",
            sent,
            told,
        )
        .await;
    }
    let path = format!(
        "fitness/live-workout/{}/finish",
        good["id"].as_str().unwrap()
    );
    let sent = end(json!({}));
    live.keys += 1;
    let key = live.keys;
    for (told, key, sent) in [
        ("", key, sent.clone()),
        ("with the same key", key, sent.clone()),
        ("with another key", key + 1, sent.clone()),
        (
            "with another key and an unknown workout",
            key + 2,
            end(json!({"workoutId":id("WORKOUT", 699)})),
        ),
    ] {
        let request = live
            .with_key(friend, app, Method::POST, &path, sent, key)
            .await;
        live.answers
            .add(
                format!("live-friend POST /api/v1/fitness/live-workout/NOW/finish {told}")
                    .trim_end()
                    .into(),
                request,
            )
            .await;
    }
    live.keys += 3;
    live.read(friend, app, "fitness/live-workout", "when it is over")
        .await;
    live.rows(friend, "it is over in the app").await;

    // The clock of a phone can be a little ahead. There is no plan here.
    for told in ["in an hour", "in two minutes"] {
        let ahead = json!({"id":"OWN61","startedAt":time(told)});
        let path = "fitness/live-workout";
        live.send(empty, app, Method::POST, path, ahead, told).await;
    }
    live.rows(empty, "it began in the app").await;
    live.keys += 1;
    let key = live.keys;
    let gone = live.now(empty, app).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for (told, path) in [
        ("", gone.as_str()),
        ("with the same key", &gone),
        ("with the same key for another", "LIVE601"),
    ] {
        let path = format!("fitness/live-workout/{path}");
        let request = live
            .with_key(empty, app, Method::DELETE, &path, Value::Null, key)
            .await;
        live.answers
            .add(
                format!("live-empty DELETE /api/v1/{now} {told}")
                    .trim_end()
                    .into(),
                request,
            )
            .await;
    }
    let nil = "fitness/live-workout/00000000-0000-0000-0000-000000000000";
    live.send(empty, app, Method::DELETE, nil, Value::Null, "")
        .await;

    // A workout that nobody can read keeps others from a start, and a save replaces it.
    let (web, live_id) = (Way::Web, "fitness/live/LIVE602");
    let any = json!({"routineId":""});
    live.send(broken, web, Method::POST, "fitness/live", any, "")
        .await;
    let any = json!({"id":"OWN61","startedAt":began});
    live.send(broken, app, Method::POST, "fitness/live-workout", any, "")
        .await;
    let mut any = saved(&of_web, "device-one");
    live.send(broken, web, Method::PATCH, live_id, any.clone(), "")
        .await;
    any["version"] = json!(7);
    live.send(
        broken,
        web,
        Method::PATCH,
        live_id,
        any,
        "with another version",
    )
    .await;
    let app_id = "fitness/live-workout/LIVE602";
    live.send(broken, app, Method::PUT, app_id, good, "").await;
    live.rows(broken, "these").await;
    live.send(broken, web, Method::DELETE, live_id, Value::Null, "")
        .await;

    // This one began long ago. Its device may repeat what it saved on the version before, and
    // a phone cannot end it now.
    let workout = live.now(old, Way::Web).await;
    let mut again = saved(&workout, "device-old");
    again["version"] = json!(3);
    again["title"] = json!("Old lift again");
    live.send(
        old,
        Way::Web,
        Method::PATCH,
        "fitness/live/NOW",
        again,
        "from the device of the fixture",
    )
    .await;
    let workout = live.now(old, app).await;
    let end = |at: &str| {
        let mut sent = workout.clone();
        sent["endedAt"] = json!(at);
        sent["visibility"] = json!("private");
        sent["workoutId"] = workout["workoutId"].clone();
        sent
    };
    live.send(
        old,
        app,
        Method::POST,
        "fitness/live-workout/NOW/finish",
        end(time("an hour ago")),
        "an hour ago",
    )
    .await;
    live.send(
        old,
        app,
        Method::POST,
        "fitness/live-workout/NOW/finish",
        end("2026-02-27T12:45:30.499Z"),
        "",
    )
    .await;
    live.rows(old, "it is over in the app").await;
}

/// Two requests that come at once, in both orders where there is one.
async fn at_once(live: &mut Live<'_>, full: &Person<'_>) {
    let (web, app) = (Way::Web, Way::App);
    let start = json!({"routineId":"ROUTINE601"});
    let two = [
        live.request(full, web, Method::POST, "fitness/live", start.clone())
            .await,
        live.request(full, web, Method::POST, "fitness/live", start)
            .await,
    ];
    live.at_once(full, ["begin", "begin"], two, Both::Begin)
        .await;
    live.send(
        full,
        web,
        Method::DELETE,
        "fitness/live/NOW",
        Value::Null,
        "after two at once",
    )
    .await;
    live.keys += 1;
    let (key, start) = (
        live.keys,
        json!({"id":"OWN63","startedAt":time("an hour ago")}),
    );
    let path = "fitness/live-workout";
    let two = [
        live.with_key(full, app, Method::POST, path, start.clone(), key)
            .await,
        live.with_key(full, app, Method::POST, path, start, key)
            .await,
    ];
    live.at_once(
        full,
        ["begin in the app", "the same with one key"],
        two,
        Both::Key,
    )
    .await;
    live.send(
        full,
        app,
        Method::DELETE,
        "fitness/live-workout/NOW",
        Value::Null,
        "after two at once",
    )
    .await;

    for (first, second) in [
        ("save", "save in the app"),
        ("save in the app", "save"),
        ("finish", "save in the app"),
        ("save", "finish in the app"),
        ("finish", "finish in the app"),
        ("finish in the app", "finish"),
        ("discard", "finish in the app"),
        ("discard in the app", "finish"),
        ("finish", "discard in the app"),
    ] {
        live.begin(full).await;
        let one = live.now(full, web).await;
        let other = live.now(full, app).await;
        let mut requests = vec![];
        for what in [first, second] {
            let in_app = what.ends_with("app");
            let (method, end) = match what.split(' ').next().unwrap() {
                "save" => (if in_app { Method::PUT } else { Method::PATCH }, ""),
                "finish" => (Method::POST, "/finish"),
                _ => (Method::DELETE, ""),
            };
            let sent = if method == Method::DELETE {
                Value::Null
            } else if in_app {
                let mut sent = other.clone();
                sent["title"] = json!("In the app");
                let set = &mut sent["exercises"][1]["sets"][0];
                set["completed"] = json!(true);
                set["completedAt"] = json!("2026-02-27T12:20:00.000Z");
                if method == Method::POST {
                    sent["endedAt"] = json!("2026-02-27T12:30:00.000Z");
                    sent["visibility"] = json!("private");
                }
                sent
            } else {
                let mut sent = saved(&one, "device-second");
                sent["title"] = json!("On the website");
                tick(
                    &mut sent["document"]["exercises"][0]["sets"][1],
                    Some("61"),
                    Some(7),
                    "2026-02-27T12:15:00.000Z",
                );
                if method == Method::POST {
                    sent["timeZone"] = json!("UTC");
                    sent["visibility"] = json!("private");
                    sent["endChoice"] = json!("last-set");
                    sent["activityId"] = one["activityId"].clone();
                }
                sent
            };
            let (way, path) = if in_app {
                (app, "live-workout")
            } else {
                (web, "live")
            };
            let path = format!("fitness/{path}/NOW{end}");
            requests.push(live.request(full, way, method, &path, sent).await);
        }
        let requests = requests.try_into().unwrap();
        live.at_once(full, [first, second], requests, Both::Change)
            .await;
        if body(full.get(app, "fitness/live-workout"), 200).await["workout"].is_object() {
            let request = live
                .request(full, web, Method::DELETE, "fitness/live/NOW", Value::Null)
                .await;
            assert_eq!(request.send().await.unwrap().status(), 204);
        }
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    BEGAN.set(Utc::now()).unwrap();
    // All are whole minutes apart, like the time that the program adds to a start.
    let now = Utc::now();
    let at = |distance: TimeDelta| {
        let at: DateTime<Utc> = now + distance;
        at.to_rfc3339_opts(SecondsFormat::Millis, true)
    };
    let hour = TimeDelta::hours(1);
    let times = vec![
        (at(-hour), "an hour ago"),
        (at(-hour / 2), "half an hour ago"),
        (at(hour), "in an hour"),
        (at(hour / 30), "in two minutes"),
        (at(-hour * 72), "three days ago"),
    ];
    TIMES.set(times).unwrap();
    let mut setup = Setup::new().await;
    let (client, auth) = (&setup.client.clone(), &setup.auth.clone());
    let mut people = vec![];
    for id in [
        "live-full",
        "live-friend",
        "live-empty",
        "live-old",
        "live-broken",
    ] {
        people.push(Person::sign_in(client, auth, id, 1).await);
    }
    let [full, friend, empty, old, broken] = &people[..] else {
        unreachable!()
    };
    let long_ago = "1900-01-01T00:00:00Z".parse().unwrap();
    let writer = database("writer", "WRITER_PARITY_DB_PASSWORD");
    let mut live = Live {
        answers: Answers::new(client, &[], long_ago, &IDS, named),
        auth,
        writer: PgPool::connect(&writer).await.unwrap(),
        keys: 200,
        seen: vec![],
    };
    for person in [full, old, broken] {
        for (way, path) in [
            (Way::Web, "fitness/live"),
            (Way::Web, "fitness/live/LIVE601"),
            (Way::Web, "fitness/live/LIVE602"),
            (Way::App, "fitness/live-workout"),
        ] {
            live.read(person, way, path, "").await;
        }
    }
    on_the_website(&mut live, full, friend).await;
    too_much(&mut live, empty).await;
    in_the_app(&mut live, friend, empty, old, broken).await;
    // A server counts the requests of an account in a minute, and a new one starts at 0.
    drop(setup);
    setup = Setup::new().await;
    at_once(&mut live, full).await;
    drop(setup);
    for answer in &live.answers.found {
        let wait = &answer["headers"]["retry-after"];
        assert!(wait.is_null(), "{answer}");
    }
    live.answers
        .compare("live_workout", include_str!("live_workout_answers.json"));
}
