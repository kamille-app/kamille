//! Every answer about exercises, routines, workouts, their charts and the preferences, whole,
//! on the website and in the app. What the server itself shows of workouts is here too: the
//! summary, the week and the goals. `fitness_answers.sql` has the accounts.
//!
//! The workout that is going on has a test of its own, and so have the four tools for
//! assistants. Weights and photos are in `health_answers.rs`, and how Hevy and Strava are
//! connected is in `connections_answers.rs`.
use super::{Answers, Setup, URL, signed_address};
use crate::direct_sharing::{Person, Way, body};
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveDateTime, TimeDelta, Utc};
use regex::{Captures, Regex};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    sync::{LazyLock, OnceLock},
    time::Duration,
};

/// An id of the fixture, or one that only this person uses.
pub fn id(kind: &str, number: u32) -> String {
    let start = match kind {
        "WORKOUT" => "a7a10000".into(),
        "EXERCISE" => "e7a10000".into(),
        "ROUTINE" => "b7a10000".into(),
        "FILE" => "f7a10000".into(),
        "STRAVA" => "57a10000".into(),
        "LIVE" => "17a10000".into(),
        "KEY" => "c7a10000".into(),
        own => format!("d7a1000{own}"),
    };
    format!("{start}-0000-4000-8000-{number:012}")
}

/// All of them, which an answer shows as they are. The database makes up every other.
pub static IDS: LazyLock<String> = LazyLock::new(|| {
    let kinds = ["WORKOUT", "EXERCISE", "ROUTINE", "FILE", "STRAVA", "LIVE"];
    let own = ["1", "2", "3", "4", "5", "6"];
    let all = kinds.into_iter().chain(own);
    let all = all.flat_map(|kind| (0..700).map(move |number| id(kind, number)));
    all.collect::<Vec<_>>().join(" ")
});

/// Put the id for a name such as `WORKOUT7`. `OWN7` is another one for each person.
pub fn fill(person: usize, text: &str) -> String {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(WORKOUT|EXERCISE|ROUTINE|LIVE|OWN)(\d+)").unwrap());
    let own = person.to_string();
    let put = |found: &Captures| {
        let kind = if &found[1] == "OWN" { &own } else { &found[1] };
        id(kind, found[2].parse().unwrap())
    };
    NAME.replace_all(text, put).into_owned()
}

/// When the requests began. What has a later time is new.
pub static BEGAN: OnceLock<DateTime<Utc>> = OnceLock::new();

/// Every time that is new gets one name, and so does the day that it is now. The others are
/// long ago, and stay.
pub fn prepare(body: &mut Value) {
    match body {
        Value::String(text) => {
            let at = DateTime::parse_from_rfc3339(text).map(|at| at.to_utc());
            let plain = || NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f");
            let at = at.or_else(|_| plain().map(|at| at.and_utc()));
            if at.is_ok_and(|at| at >= *BEGAN.get().unwrap() && at <= Utc::now()) {
                *text = "<now>".into();
            } else if text.contains("X-Amz-Signature=") {
                *text = signed_address(text);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(prepare),
        Value::Object(fields) => {
            if let Some(today) = fields.get_mut("today").filter(|day| day.is_string()) {
                *today = json!("<today>");
            }
            fields.values_mut().for_each(prepare);
        }
        _ => {}
    }
}

/// The time in which the workouts of the fixture are.
const ALL: &str = "from=2026-02-01T00:00:00.000Z&to=2026-03-31T23:59:59.999Z";

/// The same time, with its end first.
const BACK: &str = "from=2026-03-31T23:59:59.999Z&to=2026-02-01T00:00:00.000Z";

/// What everybody asks for. `ALL` is the time of all workouts.
const READS: &[(Way, &str)] = &[
    (Way::Web, "analytics/fitness/overview?ALL"),
    (Way::Web, "analytics/fitness/overview?ALL&view=cardio"),
    (Way::Web, "analytics/fitness/overview?ALL&provider=strava"),
    (
        Way::Web,
        "analytics/fitness/overview?from=2026-02-02&to=2026-02-09",
    ),
    (Way::Web, "analytics/fitness/overview?from=2026-02-02"),
    (Way::Web, "analytics/fitness/overview?ALL&view=other"),
    // The end is before the start.
    (Way::Web, "analytics/fitness/overview?BACK"),
    (Way::Web, "analytics/fitness/timeseries?BACK&fill=data"),
    (Way::Web, "analytics/fitness/timeseries?BACK"),
    (Way::Web, "analytics/fitness/tops?BACK"),
    (
        Way::Web,
        "analytics/fitness/timeseries?ALL&granularity=week",
    ),
    (
        Way::Web,
        "analytics/fitness/timeseries?ALL&granularity=month&tz=Asia/Tokyo",
    ),
    (
        Way::Web,
        "analytics/fitness/timeseries?ALL&granularity=month&view=cardio",
    ),
    // The day in the zone of the viewer is another one than in UTC.
    (
        Way::Web,
        "analytics/fitness/timeseries?from=2026-02-08&to=2026-02-11T12:00:00.000Z",
    ),
    (
        Way::Web,
        "analytics/fitness/timeseries?from=2026-02-08&to=2026-02-11T12:00:00.000Z&tz=UTC&fill=data",
    ),
    (
        Way::Web,
        "analytics/fitness/timeseries?from=2026-02-16&to=2026-02-20&view=cardio",
    ),
    (
        Way::Web,
        "analytics/fitness/timeseries?ALL&granularity=month&exercise=Bench%20Press",
    ),
    (
        Way::Web,
        "analytics/fitness/timeseries?ALL&granularity=year",
    ),
    (Way::Web, "analytics/fitness/timeseries?ALL&fill=none"),
    (Way::Web, "analytics/fitness/tops?ALL"),
    (Way::Web, "analytics/fitness/tops?ALL&limit=4"),
    (
        Way::Web,
        "analytics/fitness/tops?ALL&limit=x&exercise=Bench%20Press",
    ),
    (Way::Web, "analytics/fitness/tops?ALL&view=cardio"),
    (Way::Web, "analytics/fitness/tops"),
    (Way::Web, "fitness/exercises"),
    (Way::Web, "fitness/exercises?q=%20BENCH"),
    (Way::Web, "fitness/exercises?q=LONG"),
    (Way::Web, "fitness/exercises/Bench%20Press"),
    (Way::Web, "fitness/exercises/Unlinked%20Lift"),
    (Way::Web, "fitness/exercises/Nothing"),
    (Way::Web, "fitness/page-data/exercise?name=Ended%20Press"),
    (Way::Web, "fitness/page-data/exercise?name=search"),
    (Way::Web, "fitness/page-data/exercise"),
    (Way::Web, "fitness/exercises/search?q=fit"),
    (Way::Web, "fitness/exercises/search?q=BENCH%20fit"),
    (Way::Web, "fitness/exercises/search?q=%25_&limit=1"),
    (Way::Web, "fitness/exercises/search?q=fit&limit=1&offset=1"),
    (Way::Web, "fitness/exercises/search?q=fit&limit=1&offset=9"),
    (
        Way::Web,
        "fitness/exercises/search?q=fit&muscle=triceps&equipment=barbell",
    ),
    (
        Way::Web,
        "fitness/exercises/search?q=LONG&muscle=nose&equipment=broom",
    ),
    (Way::Web, "fitness/routines"),
    (Way::Web, "fitness/routines?page=2&limit=2"),
    (Way::Web, "fitness/routines?page=x&limit=0"),
    (Way::Web, "fitness/page-data/routine?id=ROUTINE1"),
    (Way::Web, "fitness/page-data/routine?id=ROUTINE2"),
    (Way::Web, "fitness/page-data/routine?id=ROUTINE4"),
    (Way::Web, "fitness/page-data/routine?id=1"),
    (Way::Web, "fitness/page-data/routine"),
    (Way::Web, "fitness/summary"),
    (Way::Web, "fitness/summary?source=strava&tz=UTC"),
    (
        Way::Web,
        "fitness/summary?source=other&sport=run&limit=1&page=2",
    ),
    (Way::Web, "fitness/summary?q=%25&limit=3"),
    (Way::Web, "fitness/summary?q=notes"),
    (
        Way::Web,
        "fitness/summary?from=2026-02-09&to=2026-02-10&tz=Asia/Tokyo",
    ),
    (Way::Web, "fitness/summary?page=99"),
    (Way::Web, "fitness/summary?sport=chess&q=LONG"),
    (Way::Web, "fitness/summary?from=soon"),
    (Way::Web, "fitness/preferences"),
    (
        Way::Web,
        "training-week?week=2026-02-10&timeZone=America/New_York",
    ),
    (Way::Web, "training-week?week=2026-02-17"),
    (Way::Web, "training-week?week=soon"),
    (Way::App, "fitness/exercises?q=fit"),
    (
        Way::App,
        "fitness/exercises?q=%25_&equipment=kettlebell&muscle=traps",
    ),
    (
        Way::App,
        "fitness/exercises?q=LONG&limit=0&cursor=x&muscle=nose&equipment=broom",
    ),
    (Way::App, "fitness/exercises/EXERCISE1"),
    (Way::App, "fitness/exercises/EXERCISE3"),
    (Way::App, "fitness/exercises/EXERCISE7"),
    (Way::App, "fitness/exercises/EXERCISE8"),
    (Way::App, "fitness/exercises/EXERCISE21"),
    (Way::App, "fitness/exercises/EXERCISE101"),
    (Way::App, "fitness/exercises/EXERCISE301"),
    (Way::App, "fitness/exercises/one"),
    (Way::App, "fitness/exercise-history?name=Bench%20Press"),
    (Way::App, "fitness/exercise-history?name=Unlinked%20Lift"),
    (Way::App, "fitness/exercise-history?name=Nothing"),
    (Way::App, "fitness/exercise-history"),
    (Way::App, "fitness/records?q=PRESS"),
    (Way::App, "fitness/records?q=LONG&limit=101&cursor=x"),
    (Way::App, "fitness/routines/ROUTINE1"),
    (Way::App, "fitness/routines/ROUTINE2"),
    (Way::App, "fitness/routines/ROUTINE3"),
    (Way::App, "fitness/routines/ROUTINE4"),
    (Way::App, "fitness/routines/ROUTINE5"),
    (Way::App, "fitness/routines/ROUTINE101"),
    (Way::App, "fitness/routines/one"),
    (Way::App, "fitness/routines?limit=0&cursor=x"),
    (Way::App, "fitness/workouts?source=manual"),
    (Way::App, "fitness/workouts?source=hevy"),
    (Way::App, "fitness/workouts?source=strava&timeZone=UTC"),
    (Way::App, "fitness/workouts?sport=strength&q=PUSH"),
    (Way::App, "fitness/workouts?q=_100%25"),
    (Way::App, "fitness/workouts?q=NOTES"),
    (
        Way::App,
        "fitness/workouts?from=2026-02-09T23:30:00.000Z&to=2026-02-10T04:30:00.000Z",
    ),
    (Way::App, "fitness/workouts?timeZone=Mars/Base"),
    (
        Way::App,
        "fitness/workouts?limit=0&cursor=x&from=soon&to=2026-02-01&sport=chess&source=other&q=LONGLONG",
    ),
    (Way::App, "fitness/statistics?ALL"),
    (Way::App, "fitness/statistics?BACK"),
    (
        Way::App,
        "fitness/statistics?ALL&view=cardio&timeZone=Asia/Tokyo",
    ),
    (
        Way::App,
        "fitness/statistics?from=2026-02-08T00:00:00.000Z&to=2026-02-11T12:00:00.000Z&interval=day&exercise=Bench%20Press",
    ),
    (
        Way::App,
        "fitness/statistics?to=2026-03-31T00:00:00.000Z&interval=month",
    ),
    (
        Way::App,
        "fitness/statistics?view=other&interval=year&from=x&to=x&timeZone=Mars/Base&exercise=LONGLONG",
    ),
    (Way::App, "fitness/preferences"),
    (
        Way::App,
        "training-week?date=2026-02-10&timeZone=America/New_York",
    ),
    (Way::App, "training-week?date=2026-02-17"),
    (Way::App, "training-week?date=soon&timeZone=Mars/Base"),
];

/// Lists that are read page by page, to the end.
const PAGES: &[(Way, &str)] = &[
    (Way::App, "fitness/exercises?q=fit&limit=1"),
    (Way::App, "fitness/records?limit=3"),
    (Way::App, "fitness/routines?limit=1"),
    (Way::App, "fitness/workouts?limit=4"),
];

/// Everybody asks for each of these workouts in both ways.
const WORKOUTS: &[&str] = &[
    "WORKOUT1",
    "WORKOUT2",
    "WORKOUT3",
    "WORKOUT4",
    "WORKOUT5",
    "WORKOUT6",
    "WORKOUT7",
    "WORKOUT10",
    "WORKOUT11",
    "WORKOUT12",
    "WORKOUT13",
    "WORKOUT15",
    "WORKOUT16",
    "WORKOUT101",
    "WORKOUT303",
    "one",
];

/// A change: its method, path, the number of its `Idempotency-Key` and its body.
type Change = (Way, Method, &'static str, Option<u32>, Value);

fn app(method: Method, path: &'static str, key: u32, sent: Value) -> Change {
    (Way::App, method, path, Some(key), sent)
}
fn web(method: Method, path: &'static str, sent: Value) -> Change {
    (Way::Web, method, path, None, sent)
}
/// An object with some of its fields changed.
fn with(mut one: Value, other: Value) -> Value {
    for (name, value) in other.as_object().unwrap() {
        one[name] = value.clone();
    }
    one
}

fn exercises_in_the_app() -> Vec<Change> {
    let (path, one) = ("fitness/exercises", "fitness/exercises/OWN1");
    let post = |key, sent| app(Method::POST, path, key, sent);
    let put = |path, key, sent| app(Method::PUT, path, key, sent);
    let new = json!({"id":"OWN1","name":"  New lift ","trackingType":"weight_reps","equipment":"barbell",
        "primaryMuscles":["biceps","biceps"],"secondaryMuscles":["biceps","forearms"],"instructions":" Slowly "});
    let other = json!({"name":"Newer lift","trackingType":"duration","equipment":null,
        "primaryMuscles":["biceps"],"secondaryMuscles":[],"instructions":null});
    vec![
        post(1, new.clone()),
        post(1, new.clone()),
        post(1, with(new.clone(), json!({"name":"Another"}))),
        post(2, with(new.clone(), json!({"name":"Another"}))),
        post(3, with(new.clone(), json!({"id":"OWN2","name":"NEW LIFT"}))),
        post(
            4,
            with(
                new.clone(),
                json!({"id":"OWN2","name":"Timed","trackingType":"duration","equipment":null}),
            ),
        ),
        post(
            5,
            with(new.clone(), json!({"id":"OWN3","trackingType":"guess"})),
        ),
        post(
            6,
            with(new.clone(), json!({"id":"OWN3","primaryMuscles":["nose"]})),
        ),
        post(7, with(new.clone(), json!({"id":"OWN3","name":" "}))),
        post(8, with(new.clone(), json!({"id":"one"}))),
        post(9, json!({})),
        (Way::App, Method::POST, path, None, new),
        put(one, 11, other.clone()),
        put(one, 11, other.clone()),
        put(one, 12, with(other.clone(), json!({"name":"Timed"}))),
        put(one, 13, json!({"name":"Newer lift"})),
        put(
            "fitness/exercises/EXERCISE1",
            14,
            with(
                other.clone(),
                json!({"name":"Bench","trackingType":"weight_reps"}),
            ),
        ),
        put("fitness/exercises/EXERCISE8", 15, other.clone()),
        put("fitness/exercises/EXERCISE21", 16, other.clone()),
        put("fitness/exercises/one", 17, other),
        app(Method::DELETE, "fitness/exercises/OWN1", 18, Value::Null),
        app(Method::DELETE, "fitness/exercises/OWN1", 18, Value::Null),
        app(Method::DELETE, "fitness/exercises/OWN1", 19, Value::Null),
        app(
            Method::DELETE,
            "fitness/exercises/EXERCISE21",
            20,
            Value::Null,
        ),
        app(Method::DELETE, "fitness/exercises/one", 21, Value::Null),
    ]
}

fn routines_in_the_app() -> Vec<Change> {
    let (path, one) = ("fitness/routines", "fitness/routines/OWN11");
    let post = |key, sent| app(Method::POST, path, key, sent);
    let put = |path, key, sent| app(Method::PUT, path, key, sent);
    let set = json!({"kind":"working","weightKg":null,"reps":null,"repRange":null,"durationSeconds":45,"distanceMeters":null});
    let new = json!({"id":"OWN11","name":" App day ","notes":" ","exercises":[
        {"exerciseId":"EXERCISE21","notes":" Deep ","restSeconds":60,"supersetGroup":2,"sets":[
            {"kind":"warmup","weightKg":20.005,"reps":5},{"kind":"working","weightKg":100,"repRange":{"min":5,"max":8},"durationSeconds":9}]},
        {"exerciseId":"OWN2","sets":[set]},{"exerciseId":"EXERCISE22","sets":[]}]});
    let uses = |exercise: &str| json!({"id":"OWN12","exercises":[{"exerciseId":exercise,"notes":null,"restSeconds":null,"supersetGroup":null,"sets":[set]}]});
    let changed = json!({"name":"Changed day","notes":"Short","exercises":[
        {"exerciseId":"OWN2","notes":null,"restSeconds":null,"supersetGroup":null,"sets":[with(set.clone(), json!({"durationSeconds":50}))]}]});
    let copy = |path, key, id: &str| app(Method::POST, path, key, json!({"id":id}));
    let remove = |path, key| app(Method::DELETE, path, key, Value::Null);
    vec![
        post(31, new.clone()),
        post(31, new.clone()),
        post(31, with(new.clone(), json!({"name":"Another"}))),
        post(32, new.clone()),
        post(33, with(new.clone(), uses("EXERCISE1"))),
        post(34, with(new.clone(), uses("EXERCISE7"))),
        post(
            35,
            with(
                new.clone(),
                json!({"id":"OWN13","exercises":[{"exerciseId":"OWN2","sets":[
            {"kind":"working","repRange":{"min":9,"max":8}}]}]}),
            ),
        ),
        post(
            36,
            with(new.clone(), json!({"id":"OWN13","name":"","exercises":[]})),
        ),
        post(37, with(new.clone(), json!({"id":"OWN13","exercises":{}}))),
        post(
            38,
            with(
                new,
                json!({"id":"OWN13","name":"Nothing in it","exercises":[]}),
            ),
        ),
        put(one, 41, changed.clone()),
        put(one, 41, changed.clone()),
        put(one, 42, json!({"name":"Changed day"})),
        put("fitness/routines/ROUTINE2", 43, changed.clone()),
        put("fitness/routines/ROUTINE4", 44, changed.clone()),
        put("fitness/routines/one", 45, changed.clone()),
        put(
            one,
            46,
            with(
                changed,
                json!({"exercises":[{"exerciseId":"EXERCISE699","notes":null,"restSeconds":null,"supersetGroup":null,"sets":[set]}]}),
            ),
        ),
        copy("fitness/routines/ROUTINE1/duplicate", 51, "OWN14"),
        copy("fitness/routines/ROUTINE1/duplicate", 51, "OWN14"),
        copy("fitness/routines/ROUTINE2/duplicate", 52, "OWN15"),
        copy("fitness/routines/ROUTINE2/duplicate", 53, "OWN11"),
        copy("fitness/routines/ROUTINE4/duplicate", 54, "OWN16"),
        copy("fitness/routines/ROUTINE1/duplicate", 55, "one"),
        // One exercise has more sets than the app can have.
        copy("fitness/routines/ROUTINE302/duplicate", 61, "OWN16"),
        remove("fitness/routines/OWN13", 56),
        remove("fitness/routines/OWN13", 56),
        remove("fitness/routines/OWN13", 57),
        // The key of another request, and the first routine with an escaped letter.
        remove("fitness/routines/ROUTINE1", 56),
        remove(
            "fitness/routines/%627a10000-0000-4000-8000-000000000001",
            60,
        ),
        remove("fitness/routines/ROUTINE2", 58),
        remove("fitness/routines/one", 59),
    ]
}

fn workouts_in_the_app() -> Vec<Change> {
    let post = |key, sent| app(Method::POST, "fitness/workouts", key, sent);
    let put = |path, key, sent| app(Method::PUT, path, key, sent);
    let set = |kg: Value| json!({"kind":"working","weightKg":kg,"reps":5,"durationSeconds":null,"distanceMeters":null});
    let lift = json!({"id":"OWN21","title":" Lunch lift ","notes":"  ","sport":"strength","startedAt":"2026-02-27T12:00:00.000Z",
        "durationSeconds":900,"visibility":"friends","exercises":[
            {"exerciseId":"EXERCISE21","sets":[set(json!(80.005)),{"kind":"warmup","weightKg":0,"reps":10,"durationSeconds":4}]},
            {"exerciseId":"OWN2","sets":[{"kind":"working","durationSeconds":45}]}]});
    let run = json!({"id":"OWN22","title":"Lunch run","sport":"run","startedAt":"2026-02-28T12:00:00.000Z","durationSeconds":1200,
        "visibility":"public","distanceMeters":3000,"averageHeartRateBpm":140,"elevationGainMeters":10,"caloriesKcal":200,
        "maxHeartRateBpm":170,"perceivedExertion":7,"exercises":[]});
    let whole = json!({"title":"Longer lift","notes":null,"sport":"strength","startedAt":"2026-02-27T12:00:00.000Z",
        "durationSeconds":1000,"visibility":"private","distanceMeters":null,"averageHeartRateBpm":null,
        "exercises":[{"exerciseId":"EXERCISE21","sets":[set(json!(90))]}]});
    let bench = with(
        whole.clone(),
        json!({"exercises":[{"exerciseId":"EXERCISE8","sets":[set(json!(61))]}]}),
    );
    let same = with(
        whole.clone(),
        json!({"title":"Hidden lift","startedAt":"2026-02-26T08:00:00.000Z","durationSeconds":900,
            "exercises":[{"exerciseId":"EXERCISE1","sets":[with(set(json!(60)), json!({"reps":8}))]}]}),
    );
    let id = |path, key, id: &str| app(Method::POST, path, key, json!({"id":id}));
    let remove = |path, key| app(Method::DELETE, path, key, Value::Null);
    let again = |path, key| app(Method::POST, path, key, Value::Null);
    let refresh = |path| (Way::App, Method::POST, path, None, Value::Null);
    vec![
        post(61, lift.clone()),
        post(61, lift.clone()),
        post(61, run.clone()),
        post(62, lift.clone()),
        post(63, run.clone()),
        post(
            64,
            with(
                run.clone(),
                json!({"id":"OWN23","startedAt":"2090-01-01T00:00:00.000Z"}),
            ),
        ),
        post(
            65,
            with(run.clone(), json!({"id":"OWN23","startedAt":"soon"})),
        ),
        post(
            66,
            with(run.clone(), json!({"id":"OWN23","perceivedExertion":11})),
        ),
        post(
            67,
            with(lift.clone(), json!({"id":"OWN23","distanceMeters":5})),
        ),
        post(
            68,
            with(
                lift.clone(),
                json!({"id":"OWN23","exercises":[{"exerciseId":"EXERCISE1","sets":[set(json!(1))]}]}),
            ),
        ),
        post(
            69,
            with(
                lift.clone(),
                json!({"id":"OWN24","exercises":[{"exerciseId":"OWN2","sets":[set(json!(1))]}]}),
            ),
        ),
        post(70, with(lift.clone(), json!({"id":"WORKOUT1"}))),
        put("fitness/workouts/OWN21", 71, whole.clone()),
        put("fitness/workouts/OWN21", 71, whole.clone()),
        put(
            "fitness/workouts/OWN21",
            72,
            with(whole.clone(), json!({"exercises":[]})),
        ),
        put(
            "fitness/workouts/OWN21",
            73,
            with(
                whole.clone(),
                json!({"startedAt":"2090-01-01T00:00:00.000Z"}),
            ),
        ),
        put(
            "fitness/workouts/OWN22",
            74,
            with(whole.clone(), json!({"sport":"walk","exercises":[]})),
        ),
        // This exercise has a duration and no weight, and the other one is nobody's.
        put(
            "fitness/workouts/OWN21",
            98,
            with(
                whole.clone(),
                json!({"exercises":[{"exerciseId":"OWN2","sets":[with(set(json!(1)), json!({"reps":null}))]}]}),
            ),
        ),
        put(
            "fitness/workouts/OWN21",
            99,
            with(
                whole.clone(),
                json!({"exercises":[{"exerciseId":"EXERCISE699","sets":[set(json!(1))]}]}),
            ),
        ),
        // The first was sent to Hevy, 4 is from there and an admin hid 15.
        put("fitness/workouts/WORKOUT1", 75, bench.clone()),
        put("fitness/workouts/WORKOUT4", 76, bench.clone()),
        put(
            "fitness/workouts/WORKOUT15",
            77,
            with(bench.clone(), json!({"visibility":"friends"})),
        ),
        // The sets stay as they are, which goes another way than new ones.
        put(
            "fitness/workouts/WORKOUT15",
            96,
            with(same.clone(), json!({"visibility":"public"})),
        ),
        put("fitness/workouts/WORKOUT15", 97, same),
        put("fitness/workouts/WORKOUT12", 78, bench.clone()),
        put("fitness/workouts/one", 79, bench),
        id("fitness/workouts/OWN21/save-as-routine", 81, "OWN25"),
        id("fitness/workouts/OWN21/save-as-routine", 81, "OWN25"),
        id("fitness/workouts/WORKOUT3/save-as-routine", 82, "OWN26"),
        id("fitness/workouts/OWN22/save-as-routine", 83, "OWN27"),
        id("fitness/workouts/WORKOUT12/save-as-routine", 84, "OWN27"),
        id("fitness/workouts/WORKOUT16/save-as-routine", 88, "OWN27"),
        again("fitness/workouts/WORKOUT2/retry-hevy-export", 85),
        again("fitness/workouts/WORKOUT2/retry-hevy-export", 85),
        again("fitness/workouts/WORKOUT7/retry-hevy-export", 86),
        again("fitness/workouts/one/retry-hevy-export", 87),
        refresh("fitness/workouts/WORKOUT5/refresh"),
        refresh("fitness/workouts/WORKOUT6/refresh"),
        refresh("fitness/workouts/WORKOUT302/refresh"),
        refresh("fitness/workouts/WORKOUT1/refresh"),
        refresh("fitness/workouts/WORKOUT12/refresh"),
        refresh("fitness/workouts/one/refresh"),
        remove("fitness/workouts/OWN22", 91),
        remove("fitness/workouts/OWN22", 91),
        remove("fitness/workouts/OWN22", 92),
        remove("fitness/workouts/WORKOUT4", 93),
        remove("fitness/workouts/WORKOUT1", 94),
        remove("fitness/workouts/one", 95),
    ]
}

fn on_the_website() -> Vec<Change> {
    let (post, patch) = (Method::POST, Method::PATCH);
    let delete = |path| web(Method::DELETE, path, Value::Null);
    let lift = json!({"name":" Web lift ","trackingType":"weight_reps","equipment":"","primaryMuscles":["chest","chest"],
        "secondaryMuscles":["chest","triceps"],"instructions":" "});
    let plan = json!([{"exerciseId":"EXERCISE21","restSeconds":"90","supersetId":"","notes":" ","sets":[
        {"weightKg":"30.755","reps":"12","setType":"normal"},{"weightKg":"","repRangeStart":5,"repRangeEnd":8,"setType":"warmup"}]}]);
    let routine = json!({"id":"OWN31","name":" Web day ","notes":" Notes ","exercises":plan});
    let workout = json!({"id":"OWN41","kind":"strength","title":" Web lift ","notes":"","visibility":"private","date":"2025-11-02",
        "timeZone":"America/New_York","startTime":"01:25","durationSec":3600,"exercises":[
            {"exerciseId":"EXERCISE21","sets":[{"weightKg":"30.755","reps":12,"setType":"normal"},{"weightKg":10,"reps":5,"setType":"warmup"}]}]});
    let walk = json!({"id":"OWN42","kind":"cardio","sport":"walk","title":"Web walk","visibility":"other","date":"2026-02-27",
        "timeZone":"Europe/Oslo","startTime":"08:00","durationSec":1800,"distanceM":2000,"avgHr":90});
    let workouts = |sent| web(Method::POST, "fitness/workouts", sent);
    let change = |path, sent| web(Method::PATCH, path, sent);
    vec![
        web(post.clone(), "fitness/exercises", lift.clone()),
        web(post.clone(), "fitness/exercises", lift.clone()),
        web(
            post.clone(),
            "fitness/exercises",
            json!({"name":"","trackingType":"weight_reps"}),
        ),
        web(
            post.clone(),
            "fitness/exercises",
            with(lift, json!({"name":"Guess","trackingType":"guess"})),
        ),
        web(
            patch.clone(),
            "fitness/exercises/custom/EXERCISE2",
            json!({"name":"Lateral raise"}),
        ),
        web(
            patch.clone(),
            "fitness/exercises/custom/EXERCISE2",
            json!({"name":"Plank"}),
        ),
        web(
            patch.clone(),
            "fitness/exercises/custom/EXERCISE8",
            json!({"name":"Mine now"}),
        ),
        web(
            patch.clone(),
            "fitness/exercises/custom/one",
            json!({"name":"One"}),
        ),
        delete("fitness/exercises/custom/EXERCISE5"),
        delete("fitness/exercises/custom/EXERCISE5"),
        delete("fitness/exercises/custom/00000000-0000-0000-0000-000000000000"),
        web(post.clone(), "fitness/routines", routine.clone()),
        web(post.clone(), "fitness/routines", routine.clone()),
        web(
            post.clone(),
            "fitness/routines",
            with(routine.clone(), json!({"id":"ROUTINE2"})),
        ),
        web(
            post.clone(),
            "fitness/routines",
            with(
                routine.clone(),
                json!({"id":"OWN32","exercises":[{"exerciseId":"EXERCISE1","sets":[]}]}),
            ),
        ),
        web(
            post.clone(),
            "fitness/routines",
            with(routine.clone(), json!({"id":"OWN33","name":5})),
        ),
        web(
            patch.clone(),
            "fitness/routines/OWN31",
            with(routine.clone(), json!({"name":"Web day 2","exercises":[]})),
        ),
        web(patch.clone(), "fitness/routines/ROUTINE2", routine.clone()),
        web(patch.clone(), "fitness/routines/ROUTINE4", routine.clone()),
        web(patch, "fitness/routines/one", routine),
        web(
            post.clone(),
            "fitness/routines/ROUTINE1/duplicate",
            json!({"id":"OWN34"}),
        ),
        web(
            post.clone(),
            "fitness/routines/ROUTINE1/duplicate",
            json!({"id":"OWN34"}),
        ),
        web(
            post.clone(),
            "fitness/routines/ROUTINE1/duplicate",
            json!({}),
        ),
        web(
            post.clone(),
            "fitness/routines/one/duplicate",
            json!({"id":"OWN35"}),
        ),
        delete("fitness/routines/OWN34"),
        delete("fitness/routines/OWN34"),
        delete("fitness/routines/ROUTINE2"),
        workouts(workout.clone()),
        workouts(workout.clone()),
        workouts(walk.clone()),
        workouts(with(
            walk.clone(),
            json!({"id":"OWN43","date":"2090-01-01"}),
        )),
        // This time does not exist, and that zone neither.
        workouts(with(
            workout.clone(),
            json!({"id":"OWN43","date":"2026-03-08","startTime":"02:10"}),
        )),
        workouts(with(
            workout.clone(),
            json!({"id":"OWN43","timeZone":"Mars/Base"}),
        )),
        workouts(with(workout.clone(), json!({"id":"OWN43","exercises":[]}))),
        workouts(with(
            workout.clone(),
            json!({"id":"OWN43","exercises":[{"exerciseId":"EXERCISE1","sets":[{"reps":1}]}]}),
        )),
        workouts(with(walk.clone(), json!({"id":"OWN43","sport":"strength"}))),
        // The same minute comes twice on this day. Here the second one was meant.
        change(
            "fitness/workouts/OWN41",
            with(
                workout.clone(),
                json!({"preservedStart":"2025-11-02T06:25:12.000Z","visibility":"public"}),
            ),
        ),
        change(
            "fitness/workouts/OWN41",
            with(workout.clone(), json!({"exercises":[]})),
        ),
        change(
            "fitness/workouts/OWN42",
            with(walk.clone(), json!({"durationSec":null})),
        ),
        change("fitness/workouts/WORKOUT3", workout.clone()),
        change("fitness/workouts/WORKOUT4", workout.clone()),
        change(
            "fitness/workouts/WORKOUT15",
            with(workout.clone(), json!({"visibility":"public"})),
        ),
        change("fitness/workouts/WORKOUT12", workout.clone()),
        change("fitness/workouts/one", workout),
        web(
            post.clone(),
            "fitness/workouts/OWN41/routine",
            json!({"id":"OWN44"}),
        ),
        web(
            post.clone(),
            "fitness/workouts/OWN42/routine",
            json!({"id":"OWN45"}),
        ),
        web(
            post.clone(),
            "fitness/workouts/WORKOUT12/routine",
            json!({"id":"OWN45"}),
        ),
        web(post.clone(), "fitness/workouts/WORKOUT3/hevy", Value::Null),
        web(post.clone(), "fitness/workouts/WORKOUT16/hevy", Value::Null),
        web(post.clone(), "fitness/workouts/WORKOUT7/hevy", Value::Null),
        web(
            post.clone(),
            "fitness/workouts/WORKOUT5/refresh",
            Value::Null,
        ),
        web(
            post.clone(),
            "fitness/workouts/WORKOUT6/refresh",
            Value::Null,
        ),
        web(
            post.clone(),
            "fitness/workouts/WORKOUT12/refresh",
            Value::Null,
        ),
        web(
            post.clone(),
            "fitness/workouts/WORKOUT302/refresh",
            Value::Null,
        ),
        web(
            post.clone(),
            "fitness/workouts/WORKOUT7/refresh",
            Value::Null,
        ),
        web(post.clone(), "fitness/workouts/one/refresh", Value::Null),
        delete("fitness/workouts/OWN42"),
        delete("fitness/workouts/OWN42"),
        delete("fitness/workouts/WORKOUT4"),
        delete("fitness/workouts/WORKOUT3"),
        delete("fitness/workouts/one"),
    ]
}

fn preferences() -> Vec<Change> {
    let post = |sent| web(Method::POST, "fitness/preferences", sent);
    let patch = |key, sent| app(Method::PATCH, "fitness/preferences", key, sent);
    vec![
        patch(101, json!({"defaultRestSeconds":120})),
        patch(101, json!({"defaultRestSeconds":120})),
        patch(101, json!({"defaultRestSeconds":121})),
        patch(102, json!({"defaultRestSeconds":14})),
        patch(103, json!({"defaultRestSeconds":null})),
        patch(104, json!({"sendWorkoutsToHevy":"yes"})),
        patch(105, json!({})),
        post(json!({"fitnessRestSeconds":91})),
        post(
            json!({"fitnessWeightUnit":"lbs","fitnessDistanceUnit":"mi","fitnessElevationUnit":"ft"}),
        ),
        post(json!({"fitnessWeightUnit":"stone"})),
        post(json!({"fitnessRestSeconds":901})),
        post(json!({})),
    ]
}

struct Run<'a> {
    answers: Answers<'a>,
    people: &'a [&'a Person<'a>],
    auth: &'a PgPool,
}
impl Run<'_> {
    /// The address, with the ids of the fixture or of this person.
    fn path(number: usize, path: &str) -> String {
        let text = fill(number, &path.replace("ALL", ALL).replace("BACK", BACK));
        text.replace("LONG", &"x".repeat(121))
    }

    async fn reads(&mut self, reads: &[(Way, &str)]) {
        for &(way, path) in reads {
            let url = Answers::url(way, path);
            if !path.contains('?') {
                let request = self
                    .answers
                    .client
                    .get(format!("{URL}{}", Self::path(0, &url)));
                self.answers.add(format!("nobody GET {url}"), request).await;
            }
            for (number, person) in self.people.iter().enumerate() {
                let request = person.get(way, &Self::path(number + 1, path));
                self.answers
                    .add(format!("{} GET {url}", person.id), request)
                    .await;
            }
        }
    }

    /// Every page of a list, for one person after the other.
    async fn pages(&mut self, reads: &[(Way, &str)]) {
        for &(way, path) in reads {
            for (number, person) in self.people.iter().enumerate() {
                let mut next = String::new();
                for page in 1.. {
                    let address = Self::path(number + 1, path);
                    let request = person.get(way, &format!("{address}{next}"));
                    let name = format!("{} GET {} page {page}", person.id, Answers::url(way, path));
                    self.answers.add(name, request).await;
                    let answer = self.answers.found.last().unwrap();
                    let Some(cursor) = answer["body"]["nextCursor"].as_str() else {
                        break;
                    };
                    next = format!("&cursor={cursor}");
                    assert!(page < 30, "{path} does not end");
                }
            }
        }
    }

    /// Everybody sends each change before the next one.
    async fn writes(&mut self, changes: Vec<Change>) {
        for (way, method, path, key, sent) in changes {
            for (number, person) in self.people.iter().enumerate() {
                let filled = fill(number + 1, &sent.to_string());
                let filled = serde_json::from_str(&filled).unwrap();
                let request = person.send(way, method.clone(), &fill(number + 1, path), filled);
                let (client, request) = request.build_split();
                let mut request = request.unwrap();
                // `send` adds a key of its own, and this needs these or none.
                request.headers_mut().remove("idempotency-key");
                if let Some(key) = key {
                    let key = id("KEY", key).parse().unwrap();
                    request.headers_mut().insert("idempotency-key", key);
                }
                let request = RequestBuilder::from_parts(client, request);
                let key = key.map_or_else(String::new, |key| format!(" (key {key})"));
                let url = Answers::url(way, path);
                let sent = Some(&sent).filter(|sent| !sent.is_null());
                let sent = sent.map_or_else(String::new, |sent| format!(" {sent}"));
                let name = format!("{} {method} {url}{sent}{key}", person.id);
                self.answers.add(name, request).await;
            }
        }
    }

    /// What everybody has in the tables. A row that is as before is left out.
    async fn rows(&mut self, after: &str, before: &mut Vec<Value>) {
        for (number, person) in self.people.iter().enumerate() {
            let rows = sqlx::query_scalar::<_, Value>("SELECT fitness_test.rows($1)");
            let rows = rows.bind(person.id).fetch_one(self.auth).await.unwrap();
            let mut body = rows.clone();
            if let Some(old) = before.get(number) {
                for (table, rows) in body.as_object_mut().unwrap() {
                    let old = old[table].as_array().cloned().unwrap_or_default();
                    if let Some(rows) = rows.as_array_mut() {
                        let gone = old.iter().filter(|row| {
                            let same = |new: &&Value| {
                                ["id", "activity_id"].iter().all(|id| new[id] == row[id])
                            };
                            !rows.iter().any(|new| same(&new))
                        });
                        let gone = gone.count();
                        rows.retain(|row| !old.contains(row));
                        if gone > 0 && table != "effects" {
                            rows.push(json!(format!("{gone} are gone")));
                        }
                    }
                }
            }
            prepare(&mut body);
            self.answers.names.replace(&mut body);
            let name = format!("{} has after {after}", person.id);
            self.answers.found.push(json!({"request":name,"body":body}));
            before.splice(number..(number + 1).min(before.len()), [rows]);
        }
    }

    async fn refreshes(&self, person: &str, times: i32, running: bool) {
        let query = "SELECT fitness_test.refreshes($1,$2::text::uuid,$3,$4)";
        let query = sqlx::query(query).bind(person).bind(id("WORKOUT", 5));
        query
            .bind(times)
            .bind(running)
            .execute(self.auth)
            .await
            .unwrap();
    }

    /// Accounts with the same answer to one request share it.
    fn share(&mut self) {
        let mut shared: Vec<Value> = vec![];
        for mut answer in std::mem::take(&mut self.answers.found) {
            let request = answer["request"].take();
            let (who, what) = request.as_str().unwrap().split_once(' ').unwrap();
            let who = who.trim_start_matches("fit-");
            if let Some(last) = shared.last_mut() {
                let before = last["request"].take();
                let (all, same) = before.as_str().unwrap().split_once(' ').unwrap();
                if same == what && *last == answer && !all.split(',').any(|one| one == who) {
                    last["request"] = json!(format!("{all},{who} {what}"));
                    continue;
                }
                last["request"] = before;
            }
            answer["request"] = json!(format!("{who} {what}"));
            shared.push(answer);
        }
        self.answers.found = shared;
    }
}

/// Requests whose answer depends on the day, as an account for which that is known.
async fn near_today(answers: &mut Answers<'_>, today: &Person<'_>, weeks: &Person<'_>) {
    let week = body(weeks.get(Way::Web, "training-week"), 200).await;
    let day: NaiveDate = week["today"].as_str().unwrap().parse().unwrap();
    let monday = day.week(chrono::Weekday::Mon).first_day();
    let zone = week["timeZone"].as_str().unwrap().to_owned();
    // The week that is going on shows at least three days before today, so its first day
    // depends on the weekday. It is the same with and without that day in the address.
    assert!(monday.num_days_from_ce() <= day.num_days_from_ce());
    assert_eq!(week["isCurrentWeek"], true);
    for (way, name) in [(Way::Web, "week"), (Way::App, "date")] {
        let plain = body(weeks.get(way, "training-week"), 200).await;
        let dated = body(weeks.get(way, &format!("training-week?{name}={day}")), 200).await;
        assert_eq!(plain, dated);
        let days = plain["days"].as_array().unwrap();
        assert_eq!(days.len(), 7);
        let now = days.iter().filter(|day| day["isToday"] == true);
        assert_eq!(
            now.map(|day| &day["date"]).collect::<Vec<_>>(),
            [&json!(day)]
        );
    }

    let first = answers.found.len();
    let last = monday - Days::new(7);
    for (way, name) in [(Way::Web, "week"), (Way::App, "date")] {
        let path = format!("training-week?{name}={last}");
        let told = format!("fit-weeks GET {}", Answers::url(way, &path));
        answers.add(told, weeks.get(way, &path)).await;
    }
    let goals = "weekly-goals";
    answers
        .add(
            format!("fit-weeks GET /api/{goals}"),
            weeks.get(Way::Web, goals),
        )
        .await;
    for sent in [
        json!({"goal":"workouts","target":2}),
        json!({"goal":"workouts","target":8}),
        json!({"paused":true,"week":last}),
        json!({"paused":true,"week":monday - Days::new(14)}),
        json!({"goal":"workouts","on":false}),
        json!({"goal":"workouts","on":true}),
        json!({"goal":"workouts"}),
    ] {
        let request = weeks.send(Way::Web, Method::PATCH, goals, sent.clone());
        let name = format!("fit-weeks PATCH /api/{goals} {sent}");
        answers.add(name, request).await;
    }
    for answer in &mut answers.found[first..] {
        name_days(answer, monday, "monday", &zone);
    }

    let first = answers.found.len();
    for path in [
        "fitness/statistics?interval=day",
        "fitness/statistics?interval=day&view=cardio",
    ] {
        let name = format!("fit-today GET /api/v1/{path}");
        answers.add(name, today.get(Way::App, path)).await;
    }
    for answer in &mut answers.found[first..] {
        name_days(answer, day, "today", &zone);
    }
}

/// Write each day near this one as its distance, and a time as that of its day in the zone.
pub fn name_days(value: &mut Value, from: NaiveDate, word: &str, zone: &str) {
    static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d{4}-\d\d-\d\d").unwrap());
    let named = |day: NaiveDate| match (day - from).num_days() {
        0 => Some(format!("<{word}>")),
        days if days.abs() < 130 => Some(format!("<{word} {days:+}>")),
        _ => None,
    };
    match value {
        Value::String(text) => {
            // The sign in the name of such a zone is the other way round.
            let hours = if zone == "Etc/GMT+12" { -12 } else { 14 };
            let local = DateTime::parse_from_rfc3339(text)
                .map(|at| (at.to_utc() + TimeDelta::hours(hours)).naive_utc());
            if let Ok(at) = local
                && let Some(day) = named(at.date())
            {
                *text = format!("{day} {}", at.format("%H:%M:%S%.3f"));
                return;
            }
            let days = DATE.replace_all(text, |found: &Captures| {
                let day = found[0].parse().ok().and_then(named);
                day.unwrap_or_else(|| found[0].to_owned())
            });
            *text = days.replace(zone, "<zone>");
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| name_days(item, from, word, zone)),
        Value::Object(fields) => {
            for (name, field) in fields {
                // How far today is from the Monday is another number on each weekday.
                if name == "today" && word == "monday" {
                    *field = json!("<today>");
                }
                name_days(field, from, word, zone);
            }
        }
        _ => {}
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    BEGAN.set(Utc::now()).unwrap();
    let mut setup = Setup::new().await;
    let (client, auth) = (&setup.client.clone(), &setup.auth.clone());
    let mut people = vec![];
    for id in [
        "fit-full",
        "fit-friend",
        "fit-empty",
        "fit-ended",
        "fit-today",
        "fit-weeks",
    ] {
        people.push(Person::sign_in(client, auth, id, 1).await);
    }
    let everybody: Vec<&Person> = people[..4].iter().collect();
    // In place of the worker for links and for refreshes. That is tested with the jobs.
    let worker = {
        let auth = auth.clone();
        tokio::spawn(async move {
            loop {
                let work = sqlx::query_scalar::<_, bool>("SELECT fitness_test.work()");
                work.fetch_one(&auth).await.unwrap();
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
    };
    // No time of the fixture is counted from another one, and no number is one of this year.
    let long_ago = "1900-01-01T00:00:00Z".parse().unwrap();
    let mut run = Run {
        answers: Answers::new(client, &[], long_ago, &IDS, prepare),
        people: &everybody,
        auth,
    };
    run.reads(READS).await;
    run.pages(PAGES).await;
    for workout in WORKOUTS {
        for (way, zone) in [(Way::Web, "tz"), (Way::App, "timeZone")] {
            let path = format!("fitness/workouts/{workout}");
            run.reads(&[(way, &path)]).await;
            // The day of WHOOP is another one here.
            if *workout == "WORKOUT3" {
                let path = format!("{path}?{zone}=Asia/Tokyo");
                run.reads(&[(way, &path)]).await;
            }
        }
    }

    let mut before = vec![];
    run.rows("nothing", &mut before).await;
    for (what, changes) in [
        ("the exercises", exercises_in_the_app()),
        ("the routines", routines_in_the_app()),
        ("the workouts", workouts_in_the_app()),
        ("the website", on_the_website()),
        ("the preferences", preferences()),
    ] {
        // A server counts the requests of an account in a minute, and a new one starts at 0.
        if what == "the website" {
            drop(setup);
            setup = Setup::new().await;
        }
        run.writes(changes).await;
        run.rows(what, &mut before).await;
    }

    // Another process loads this workout now, and then it was loaded too often.
    for (times, running) in [(1, true), (10, false)] {
        run.refreshes("fit-full", times, running).await;
        for (way, path) in [
            (Way::App, "fitness/workouts/WORKOUT5/refresh"),
            (Way::Web, "fitness/workouts/WORKOUT5/refresh"),
        ] {
            let request = people[0].send(way, Method::POST, &fill(1, path), Value::Null);
            let why = if running {
                "while another runs"
            } else {
                "after ten"
            };
            let name = format!("fit-full POST {} {why}", Answers::url(way, path));
            run.answers.add(name, request).await;
        }
    }
    worker.abort();

    near_today(&mut run.answers, &people[4], &people[5]).await;
    for (method, path) in [
        (Method::POST, "fitness/exercises"),
        (Method::PATCH, "fitness/exercises/custom/one"),
        (Method::DELETE, "fitness/exercises/custom/one"),
        (Method::POST, "fitness/routines"),
        (Method::PATCH, "fitness/routines/one"),
        (Method::DELETE, "fitness/routines/one"),
        (Method::POST, "fitness/routines/one/duplicate"),
        (Method::POST, "fitness/workouts"),
        (Method::PATCH, "fitness/workouts/one"),
        (Method::DELETE, "fitness/workouts/one"),
        (Method::POST, "fitness/workouts/one/routine"),
        (Method::POST, "fitness/workouts/one/hevy"),
        (Method::POST, "fitness/workouts/one/refresh"),
        (Method::POST, "fitness/preferences"),
        (Method::PATCH, "weekly-goals"),
        (Method::POST, "v1/fitness/exercises"),
        (Method::PUT, "v1/fitness/exercises/one"),
        (Method::DELETE, "v1/fitness/exercises/one"),
        (Method::POST, "v1/fitness/routines"),
        (Method::PUT, "v1/fitness/routines/one"),
        (Method::DELETE, "v1/fitness/routines/one"),
        (Method::POST, "v1/fitness/routines/one/duplicate"),
        (Method::POST, "v1/fitness/workouts"),
        (Method::PUT, "v1/fitness/workouts/one"),
        (Method::DELETE, "v1/fitness/workouts/one"),
        (Method::POST, "v1/fitness/workouts/one/refresh"),
        (Method::POST, "v1/fitness/workouts/one/retry-hevy-export"),
        (Method::POST, "v1/fitness/workouts/one/save-as-routine"),
        (Method::PATCH, "v1/fitness/preferences"),
    ] {
        let request = client.request(method.clone(), format!("{URL}/api/{path}"));
        let request = request
            .header("origin", super::super::ORIGIN)
            .json(&json!({}));
        let name = format!("nobody {method} /api/{path}");
        run.answers.add(name, request).await;
    }
    nobody_sees_full(&run.answers.found);
    for answer in &run.answers.found {
        // The limit of a minute would hide what is asked for, and say another time each run.
        let wait = answer["headers"]["retry-after"].as_str();
        assert!(wait.is_none_or(|wait| wait == "900"), "{answer}");
    }
    run.share();
    run.answers
        .compare("fitness", include_str!("fitness_answers.json"));
}

/// Nobody else may see the notes of the first account, or what it has.
fn nobody_sees_full(found: &[Value]) {
    for answer in found {
        let request = answer["request"].as_str().unwrap();
        if request.starts_with("fit-full") {
            continue;
        }
        let body = answer["body"].to_string();
        for of_full in ["Full", "Hevy Squat", "strava_route", "summary_route"] {
            assert!(!body.contains(of_full), "{request}: {body}");
        }
    }
}
