//! Every answer of the health routes and tools, whole, for an account with everything,
//! one whose connections ended, one with nothing, a friend of the first, a stranger and
//! without a sign-in. Where a page also shows other features, only the part of health.
//!
//! The weather and the search for a place come from outside. A server here answers for
//! them, and what it was asked for is stored too.
use super::{super::ORIGIN, Answers, URL, database, signed_address};
use crate::{
    direct_connector_handshake::grant,
    direct_sharing::{Person, Way},
    start_behind, start_with,
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Days, NaiveDate, NaiveDateTime, NaiveTime, SecondsFormat, Timelike, Utc};
use regex::{Captures, Regex};
use reqwest::{Method, RequestBuilder};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    sync::{Arc, LazyLock, Mutex, OnceLock},
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Every id of the fixture, which makes most of them from a number, and those that the
/// requests here give to what is new.
static FIXTURE: LazyLock<String> = LazyLock::new(|| {
    let mut ids = String::from(include_str!("health_answers.sql"));
    for owner in 1..=5 {
        for kind in ["1", "2", "3", "6", "a", "b", "d", "e"] {
            for n in (0..=13).chain(101..=126) {
                writeln!(ids, "b5{owner}{kind}0000-0000-4000-8000-{n:012}").unwrap();
            }
        }
        for n in (1..=13).flat_map(|entry| (1..=4).map(move |n| entry * 100 + n)) {
            writeln!(ids, "b5{owner}40000-0000-4000-8000-{n:012}").unwrap();
        }
    }
    ids
});
const CATALOG: &str = include_str!("../../src/public/mcp/catalog.json");

/// The reads that everybody sends. `TODAY` is the day in UTC.
const READS: &[(Way, &str)] = &[
    (Way::Web, "health/whoop"),
    (Way::Web, "weather?start=2025-02-08&end=2025-02-12"),
    (Way::Web, "weather?start=2025-01-02&end=2025-01-02"),
    (Way::Web, "weather?start=2025-02-13&end=2025-02-14"),
    (Way::Web, "weather?start=TODAY&end=TODAY"),
    (Way::Web, "weather/places?q=o"),
    (Way::Web, "settings/weather"),
    (Way::Web, "integrations/apple-health"),
    (Way::Web, "calendar/events?from=2025-03-09&to=2025-03-09"),
    (Way::Web, "integrations/google-calendar/calendars"),
    (Way::Web, "fitness/progress"),
    (Way::Web, "fitness/progress?page=2&limit=4"),
    (
        Way::Web,
        "training-week?week=2025-02-17&timeZone=America%2FNew_York",
    ),
    (Way::Web, "fitness/summary"),
    (
        Way::Web,
        "fitness/workouts/FULL70000-0000-4000-8000-000000000001",
    ),
    (
        Way::Web,
        "fitness/workouts/FULL70000-0000-4000-8000-000000000002",
    ),
    (
        Way::Web,
        "fitness/workouts/FULL70000-0000-4000-8000-000000000003",
    ),
    (Way::Web, "feed"),
    (Way::Web, "analytics/areas?area=recovery&CHART"),
    (
        Way::Web,
        "analytics/areas?area=recovery&granularity=week&fill=data&CHART",
    ),
    (Way::App, "health/days?limit=3"),
    (Way::App, "health/days?limit=2&cursor=DAY"),
    (Way::App, "health/days/2025-02-17"),
    (Way::App, "health/days/2025-02-18"),
    (Way::App, "health/days/2025-02-19"),
    (Way::App, "health/days/2025-02-20"),
    (Way::App, "health/days/2025-03-09"),
    (
        Way::App,
        "health/statistics?interval=day&from=2025-02-16&to=2025-02-20",
    ),
    (Way::App, "health/statistics?interval=month&to=2025-03-31"),
    (Way::App, "apple-health"),
    (Way::App, "settings/weather/places?q=o"),
    (Way::App, "settings"),
    (Way::App, "me"),
    (Way::App, "fitness/body-check-ins"),
    (Way::App, "fitness/body-check-ins?limit=2&cursor=CHECK"),
    (
        Way::App,
        "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000007",
    ),
    (
        Way::App,
        "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000008",
    ),
    (Way::App, "fitness/body-weight"),
    (
        Way::App,
        "fitness/body-weight?from=2025-01-12&to=2025-02-10",
    ),
    (
        Way::App,
        "training-week?date=2025-02-18&timeZone=America%2FNew_York",
    ),
    (Way::App, "fitness/workouts"),
    (Way::App, "feed"),
    (
        Way::App,
        "fitness/workouts/FULL70000-0000-4000-8000-000000000001",
    ),
    (
        Way::App,
        "fitness/workouts/FULL70000-0000-4000-8000-000000000003",
    ),
];

/// Those whose answer is the same for everybody, so only one account sends them.
const REFUSED: &[(Way, &str)] = &[
    (Way::Web, "weather"),
    (Way::Web, "weather?start=2025-02-30&end=2025-03-01"),
    (Way::Web, "weather?start=2025-02-02&end=2025-02-01"),
    (Way::Web, "weather?start=2025-02-01&end=2025-03-15"),
    (Way::Web, "weather/places"),
    (Way::Web, "calendar/events?from=2025-03-09"),
    (Way::Web, "calendar/events?from=2025-03-09&to=2025-03-08"),
    (Way::Web, "calendar/events?from=2025-01-01&to=2025-03-13"),
    (Way::Web, "fitness/progress?page=x&limit=0"),
    (Way::Web, "fitness/progress?limit=99"),
    (Way::Web, "training-week?week=soon"),
    (Way::Web, "analytics/areas?area=recovery"),
    (Way::App, "health/days?limit=0&cursor=x"),
    (Way::App, "health/days?limit=101&cursor=DAY="),
    (Way::App, "health/days/2025-2-17"),
    (Way::App, "health/days/1899-12-31"),
    (Way::App, "health/days/2025-01-01"),
    (Way::App, "health/statistics?interval=year&from=x&to=y"),
    (Way::App, "settings/weather/places"),
    (Way::App, "fitness/body-check-ins?limit=x&cursor=DAY"),
    (Way::App, "fitness/body-check-ins/one"),
    (Way::App, "fitness/body-weight?from=x&to=2025-02-30"),
];

/// More of the same routes, for the account that has something there.
const MORE: &[(Way, &str)] = &[
    (Way::Web, "calendar/events?from=2025-03-08&to=2025-03-10"),
    (
        Way::Web,
        "calendar/events?from=2025-03-09&to=2025-03-09&tz=UTC",
    ),
    (
        Way::Web,
        "calendar/events?from=2025-03-09&to=2025-03-09&tz=Nowhere",
    ),
    (Way::App, "health/days"),
    (Way::App, "health/days?limit=100"),
    (
        Way::App,
        "health/statistics?interval=week&from=2025-02-03&to=2025-02-28",
    ),
    (Way::App, "fitness/body-check-ins?limit=3"),
    (
        Way::App,
        "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000004",
    ),
    (
        Way::App,
        "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000005",
    ),
    (Way::App, "fitness/body-weight?from=2025-02-20"),
];

/// A change, as in `Answers::writes`. `MINE` begins an id of the one who sends it, and
/// `FULL` one of the first account. A key is the number of one.
type Write = (Way, Method, &'static str, Option<u8>, Value);

/// Changes of the place, each with the zone whose day it begins on. Without one that is
/// the zone of the account. All are removed after each, as the days of two zones have no
/// fixed order.
fn weather() -> [(Option<&'static str>, Vec<Write>); 4] {
    const APP: &str = "settings/weather/place";
    let web = |sent| (Way::Web, Method::PUT, "settings/weather", None, sent);
    let app = |key, sent| (Way::App, Method::PUT, APP, key, sent);
    let in_last = |key, sent| {
        let path = "settings/weather/place?timeZone=Pacific%2FKiritimati";
        (Way::App, Method::PUT, path, Some(key), sent)
    };
    let place =
        |name: &str, lat: f64, lon: f64| json!({"name":name,"latitude":lat,"longitude":lon});
    let (first, last) = ("Etc/GMT+12", "Pacific/Kiritimati");
    // Halves go up, also below zero.
    [
        (
            Some(first),
            vec![
                web(json!({"temperatureUnit":"f"})),
                web(json!({"temperatureUnit":"k"})),
                web(json!({"place":place(" ", 12.25, -12.25),"timeZone":first})),
            ],
        ),
        (
            None,
            vec![
                web(json!({"place":place(" New place ", -0.05, 179.96),"temperatureUnit":"c"})),
                web(json!({"place":place("Far", 90.1, 0.)})),
                web(json!({"place":{"name":5,"latitude":1,"longitude":1}})),
                web(json!({"place":place("New", 1., 1.),"timeZone":5})),
            ],
        ),
        (
            Some(last),
            vec![
                in_last(1, place(" App place ", 60.25, 5.35)),
                in_last(1, place(" App place ", 60.25, 5.35)),
                in_last(1, place("Other", 60.25, 5.35)),
                in_last(2, place("Other", 60.25, 5.35)),
            ],
        ),
        (
            None,
            vec![
                app(Some(3), place(" ", 1., 1.)),
                app(Some(3), place("Far", 91., 1.)),
                app(Some(3), place("Far", 1., -181.)),
                app(None, place("No key", 1., 1.)),
                app(Some(3), place("App default", 1., 1.)),
            ],
        ),
    ]
}

/// The first is the same again, and the last one removes what is not there.
fn no_weather() -> Vec<Write> {
    let app = |key| {
        let path = "settings/weather/place";
        (Way::App, Method::DELETE, path, key, Value::Null)
    };
    let web = (
        Way::Web,
        Method::DELETE,
        "settings/weather",
        None,
        Value::Null,
    );
    vec![app(Some(4)), app(Some(4)), app(None), web]
}

fn check_ins() -> Vec<Write> {
    const WEB: &str = "fitness/progress";
    const APP: &str = "fitness/body-check-ins";
    let web = |sent| (Way::Web, Method::POST, WEB, None, sent);
    let app = |key, sent| (Way::App, Method::POST, APP, Some(key), sent);
    let send = |method, path, key, sent| (Way::App, method, path, Some(key), sent);
    let one = |name: &str, kind: &str, unit: &str, value: f64| json!({"name":name,"kind":kind,"unit":unit,"value":value});
    let day = "2025-03-01";
    let weight = || json!([one("Weight", "weight", "kg", 80.005)]);
    vec![
        // The units are converted, and a photo of its own is added.
        web(
            json!({"recordedAt":day,"notes":" On the website ","measurements":[
            one(" Weight ","weight","lbs",170.5), one("Waist","length","in",30.25), one("Mood","custom","of 10",7.125)],
            "fileIds":["MINE60000-0000-4000-8000-000000000004"]}),
        ),
        web(json!({"recordedAt":day,"fileIds":["MINE60000-0000-4000-8000-000000000004"]})),
        web(json!({"recordedAt":day,"fileIds":["MINE60000-0000-4000-8000-000000000005"]})),
        web(json!({"recordedAt":day,"fileIds":["FULL60000-0000-4000-8000-000000000007"]})),
        web(
            json!({"recordedAt":day,"fileIds":["MINE60000-0000-4000-8000-000000000001","MINE60000-0000-4000-8000-000000000001"]}),
        ),
        web(json!({"recordedAt":day})),
        web(json!({"recordedAt":"2025-02-30","measurements":weight()})),
        web(json!({"recordedAt":day,"measurements":[one("Weight","weight","stone",12.)]})),
        web(json!({"recordedAt":day,"measurements":[one("Weight","weight","kg",0.)]})),
        // Only the first account has this one, and it comes last.
        (
            Way::Web,
            Method::DELETE,
            "fitness/progress/FULL30000-0000-4000-8000-000000000010",
            None,
            Value::Null,
        ),
        (
            Way::Web,
            Method::DELETE,
            "fitness/progress/FULL30000-0000-4000-8000-000000000008",
            None,
            Value::Null,
        ),
        (
            Way::Web,
            Method::DELETE,
            "fitness/progress/one",
            None,
            Value::Null,
        ),
        // The app. The second is the same again, and the third another one with its key.
        app(
            5,
            json!({"id":"MINEd0000-0000-4000-8000-000000000001","date":"2025-03-02","notes":" In the app ","measurements":weight()}),
        ),
        app(
            5,
            json!({"id":"MINEd0000-0000-4000-8000-000000000001","date":"2025-03-02","notes":" In the app ","measurements":weight()}),
        ),
        app(
            5,
            json!({"id":"MINEd0000-0000-4000-8000-000000000002","date":"2025-03-02","measurements":weight()}),
        ),
        app(
            6,
            json!({"id":"MINEd0000-0000-4000-8000-000000000001","date":"2025-03-02","measurements":weight()}),
        ),
        app(
            6,
            json!({"id":"FULL30000-0000-4000-8000-000000000001","date":"2025-03-02","measurements":weight()}),
        ),
        app(
            6,
            json!({"id":"MINEd0000-0000-4000-8000-000000000003","date":"2025-03-03","measurements":[],"photoIds":["MINE60000-0000-4000-8000-000000000007"]}),
        ),
        app(
            22,
            json!({"id":"MINEd0000-0000-4000-8000-000000000005","date":"2025-03-03","measurements":[],"photoIds":["FULL60000-0000-4000-8000-000000000008"]}),
        ),
        app(
            7,
            json!({"id":"MINEd0000-0000-4000-8000-000000000004","date":"2025-03-03","measurements":[]}),
        ),
        app(
            7,
            json!({"id":"MINEd0000-0000-4000-8000-000000000004","date":"1899-03-03","measurements":weight()}),
        ),
        app(
            7,
            json!({"id":"MINEd0000-0000-4000-8000-000000000004","date":"2025-03-03","measurements":[one("A","custom","x",1.),one(" a","custom","x",1.)]}),
        ),
        app(
            7,
            json!({"id":"one","date":"2025-03-03","measurements":weight()}),
        ),
        (
            Way::App,
            Method::POST,
            APP,
            None,
            json!({"id":"MINEd0000-0000-4000-8000-000000000004","date":"2025-03-03","measurements":weight()}),
        ),
        send(
            Method::PATCH,
            "fitness/body-check-ins/MINEd0000-0000-4000-8000-000000000001",
            8,
            json!({"notes":null,"date":"2025-03-04"}),
        ),
        send(
            Method::PATCH,
            "fitness/body-check-ins/MINEd0000-0000-4000-8000-000000000001",
            9,
            json!({"measurements":[one("Hips","length","cm",99.)]}),
        ),
        send(
            Method::PATCH,
            "fitness/body-check-ins/MINEd0000-0000-4000-8000-000000000001",
            10,
            json!({"measurements":[]}),
        ),
        send(
            Method::PATCH,
            "fitness/body-check-ins/MINEd0000-0000-4000-8000-000000000003",
            11,
            json!({"photoIds":[],"measurements":weight()}),
        ),
        send(
            Method::PATCH,
            "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000007",
            12,
            json!({"photoIds":["FULL50000-0000-4000-8000-000000000001"]}),
        ),
        send(
            Method::PATCH,
            "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000004",
            13,
            json!({"notes":"Imported"}),
        ),
        send(
            Method::DELETE,
            "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000009",
            14,
            Value::Null,
        ),
        send(
            Method::DELETE,
            "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000009",
            14,
            Value::Null,
        ),
        send(
            Method::DELETE,
            "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000009",
            15,
            Value::Null,
        ),
        send(
            Method::DELETE,
            "fitness/body-check-ins/MINEd0000-0000-4000-8000-000000000003",
            16,
            Value::Null,
        ),
        // Its upload. None arrives, so nothing asks the storage.
        send(
            Method::POST,
            "fitness/photo-uploads",
            17,
            json!({"contentType":"image/jpeg","sizeBytes":1000}),
        ),
        send(
            Method::POST,
            "fitness/photo-uploads",
            17,
            json!({"contentType":"image/jpeg","sizeBytes":1001}),
        ),
        send(
            Method::POST,
            "fitness/photo-uploads",
            18,
            json!({"contentType":"text/plain","sizeBytes":1000}),
        ),
        send(
            Method::POST,
            "fitness/photo-uploads",
            18,
            json!({"contentType":"image/jpeg","sizeBytes":0}),
        ),
        send(
            Method::POST,
            "fitness/photo-uploads/FULL60000-0000-4000-8000-000000000001/complete",
            19,
            Value::Null,
        ),
        send(
            Method::POST,
            "fitness/photo-uploads/MINE60000-0000-4000-8000-000000000005/complete",
            20,
            Value::Null,
        ),
        send(
            Method::POST,
            "fitness/photo-uploads/one/complete",
            21,
            Value::Null,
        ),
    ]
}

fn calendars() -> Vec<Write> {
    const PATH: &str = "integrations/google-calendar/calendars";
    let select = |sent| (Way::Web, Method::PUT, PATH, None, sent);
    vec![
        select(
            json!({"calendarIds":["FULLa0000-0000-4000-8000-000000000001","FULLa0000-0000-4000-8000-000000000001"]}),
        ),
        select(
            json!({"calendarIds":["FULLa0000-0000-4000-8000-000000000001","FULLa0000-0000-4000-8000-000000000003"]}),
        ),
        select(
            json!({"calendarIds":["FULLa0000-0000-4000-8000-000000000002","FULLa0000-0000-4000-8000-000000000003"]}),
        ),
        select(
            json!({"calendarIds":["FULLa0000-0000-4000-8000-000000000002","b52a0000-0000-4000-8000-000000000001"]}),
        ),
        select(json!({"calendarIds":[],"other":1})),
        select(json!({"calendarIds":["one"]})),
        select(json!({"calendarIds":[]})),
    ]
}

/// What the phone sends. Two samples have one id, and the later one counts.
fn phone() -> Vec<Write> {
    const PATH: &str = "apple-health";
    const BATCH: &str = "apple-health/batches";
    let to = |connection: &str, mut rest: Value| {
        rest["connectionId"] = json!(connection);
        (Way::App, Method::POST, BATCH, None, rest)
    };
    let sources = json!([{"name":"Watch","bundleId":"com.example.watch","version":"1","device":{"model":"Sample"}},{"name":"Phone"}]);
    let id = |n: u8| format!("MINEe0000-0000-4000-8000-0000000000{n:02}");
    let sample = |n: u8, kind: &str, rest: Value| {
        let mut sample = json!({"uuid":id(n),"kind":kind,"type":format!("Sample{kind}"),"source":0,
            "start":"2025-02-17T08:00:00.1234567Z","end":"2025-02-17T08:30:00Z"});
        let fields = rest.as_object().unwrap().clone();
        sample.as_object_mut().unwrap().extend(fields);
        sample
    };
    let samples = json!([
        sample(1, "quantity", json!({"unit":"count","value":12})),
        sample(
            1,
            "quantity",
            json!({"unit":"count","value":23.5,"count":4,"minimum":1,"maximum":9,
            "timeZone":"Europe/Oslo","series":[[0,60,11.5],[60,60,12]],"metadata":{"kept":true,"long":{"value":5,"unit":"m"},"odd":[1]}})
        ),
        sample(
            2,
            "category",
            json!({"value":3,"end":null,"timeZone":"a zone"})
        ),
        sample(3, "correlation", json!({"members":[id(1),"one"]})),
        sample(
            4,
            "workout",
            json!({"workout":{"activityType":37,"durationSeconds":1800.5,
            "statistics":[{"type":"Energy","unit":"kcal","sum":200},{"type":"Energy"}],
            "events":[{"type":1,"start":"2025-02-17T08:10:00Z","end":"2025-02-17T08:11:00Z"}],
            "activities":[{"uuid":id(5),"activityType":37,"durationSeconds":60,"start":"2025-02-17T08:00:00Z","end":null}]}})
        ),
        // None of these is stored.
        sample(
            6,
            "quantity",
            json!({"unit":"count","value":"never-return"})
        ),
        sample(7, "quantity", json!({"unit":"count","value":1,"source":1})),
        sample(
            8,
            "quantity",
            json!({"unit":"count","value":1,"end":"2025-02-17T07:00:00Z"})
        ),
        sample(9, "other", json!({})),
        sample(10, "category", json!({"value":1.5})),
        "one"
    ]);
    let first = json!({"sources":sources,"samples":samples,"deleted":["one"]});
    let none = || json!({"sources":[],"samples":[],"deleted":[]});
    vec![
        // To the first account, and to one that ended.
        to("FULL90000-0000-4000-8000-000000000001", none()),
        to("b5290000-0000-4000-8000-000000000001", none()),
        to("one", none()),
        to(
            "MINE90000-0000-4000-8000-000000000001",
            json!({"sources":[]}),
        ),
        (Way::App, Method::PUT, PATH, None, Value::Null),
        (Way::App, Method::PUT, PATH, None, Value::Null),
        to("CONNECTION", first.clone()),
        to("CONNECTION", first),
        to(
            "CONNECTION",
            json!({"sources":[],"samples":[],"deleted":[id(2), id(2), "FULLe0000-0000-4000-8000-000000000001"]}),
        ),
        (Way::App, Method::GET, PATH, None, Value::Null),
    ]
}

fn phone_ends() -> Vec<Write> {
    let app = |method| (Way::App, method, "apple-health", None, Value::Null);
    let web = |method| {
        (
            Way::Web,
            method,
            "integrations/apple-health",
            None,
            Value::Null,
        )
    };
    vec![
        app(Method::DELETE),
        app(Method::DELETE),
        web(Method::GET),
        app(Method::PUT),
        web(Method::DELETE),
        web(Method::DELETE),
        app(Method::GET),
    ]
}

/// The tools, and a change of each that has one. The names of the private log come from
/// the catalog of the server.
fn tools(log: &Log) -> Vec<(String, Value)> {
    let weight = |unit: &str, value: f64| {
        json!([{"kind":"weight","name":" Weight ","unit":unit,"value":value},
        {"kind":"custom","name":"ärmel","unit":"x","value":1.25},{"kind":"length","name":"Zeh","unit":"cm","value":5}])
    };
    let entry = |id: &str, time: Option<&str>, kind: Option<u8>, note: &str| {
        let mut sent = json!({"clientRequestId":id,"note":note});
        if let Some(time) = time {
            sent["time"] = json!(time);
        }
        if let Some(kind) = kind {
            sent[&log.kind] = json!(kind);
        }
        sent
    };
    let days = json!({"from":"2025-03-08","to":"2025-03-09"});
    let (add, list, change, remove) = (
        log.tool("log_"),
        log.tool("list_"),
        log.tool("update_"),
        log.tool("delete_"),
    );
    let mut tools: Vec<(&str, Value)> = vec![
        ("list_whoop_days", json!({})),
        ("list_whoop_days", json!({"limit":2})),
        (
            "list_whoop_days",
            json!({"from":"2025-02-17","to":"2025-02-18T03:00:00Z"}),
        ),
        (
            "list_whoop_days",
            json!({"from":"2025-02-18","to":"2025-02-17"}),
        ),
        ("list_whoop_days", json!({"from":"soon"})),
        ("get_whoop_day", json!({"date":"2025-02-17"})),
        ("get_whoop_day", json!({"date":"2025-02-18"})),
        ("get_whoop_day", json!({"date":"2025-02-19"})),
        ("get_whoop_day", json!({"date":"2025-02-20"})),
        ("get_whoop_day", json!({"date":"2025-03-09"})),
        ("get_whoop_day", json!({"date":"2025-02-30"})),
        ("list_measurements", json!({})),
        (
            "list_measurements",
            json!({"limit":2,"from":"2025-01-12","to":"2025-02-01"}),
        ),
        (
            "list_measurements",
            json!({"from":"2025-02-18","to":"2025-02-17"}),
        ),
        (
            "log_measurements",
            json!({"clientRequestId":"one","recordedOn":"2025-03-05","notes":" By a tool ","measurements":weight("lbs",170.5)}),
        ),
        (
            "log_measurements",
            json!({"clientRequestId":"one","recordedOn":"2025-03-05","notes":"By a tool","measurements":weight("lbs",170.5)}),
        ),
        (
            "log_measurements",
            json!({"clientRequestId":"one","recordedOn":"2025-03-05","measurements":weight("kg",77.)}),
        ),
        (
            "log_measurements",
            json!({"clientRequestId":"two","recordedOn":"2025-03-06","measurements":[
            {"kind":"custom","name":"A","unit":"x","value":1},{"kind":"custom","name":"a ","unit":"x","value":1}]}),
        ),
        (
            "log_measurements",
            json!({"clientRequestId":"two","recordedOn":"2025-02-30","measurements":weight("kg",77.)}),
        ),
        (
            "log_measurements",
            json!({"clientRequestId":"three","measurements":weight("kg",77.)}),
        ),
        ("list_measurements", json!({"limit":2})),
        // The clocks change on the second day where the first account lives.
        (
            add,
            entry("one", Some("2025-03-09T01:30"), Some(3), " A note "),
        ),
        (
            add,
            entry("one", Some("2025-03-09T01:30"), Some(3), "A note"),
        ),
        (
            add,
            entry("one", Some("2025-03-09T01:30"), Some(4), "A note"),
        ),
        (add, entry("two", Some("2025-03-09T02:30"), None, "")),
        (
            add,
            entry("three", Some("2025-03-09T04:30:00+00:00"), None, ""),
        ),
        (add, entry("four", None, Some(4), "Now")),
        (add, entry("five", Some("soon"), Some(4), "")),
        (add, entry(" ", None, Some(4), "")),
        (add, entry("six", None, Some(8), "")),
        (list, days.clone()),
        (list, json!({"from":"2025-03-10","to":"2025-03-09"})),
    ];
    let mut changed = json!({"entryId":"ENTRY","note":null,"time":"2025-03-08T12:00:00Z"});
    changed[&log.kind] = json!(5);
    tools.extend([
        (change, changed),
        (change, json!({"entryId":"ENTRY","note":"Again"})),
        (change, json!({"entryId":"ENTRY"})),
        // One that the account before this one still has.
        (change, json!({"entryId":"THEIRS","note":"Theirs"})),
        (remove, json!({"entryId":"THEIRS"})),
        (list, days.clone()),
        (remove, json!({"entryId":"ENTRY"})),
        (remove, json!({"entryId":"ENTRY"})),
        (list, days),
    ]);
    let tools = tools.into_iter();
    tools.map(|(name, sent)| (name.to_owned(), sent)).collect()
}

/// The private log, as the catalog of the server describes it.
pub(super) struct Log {
    pub(super) names: Vec<String>,
    /// The argument that is a number up to seven.
    pub(super) kind: String,
}
pub(super) static LOG: LazyLock<Log> = LazyLock::new(|| {
    let catalog: Value = serde_json::from_str(CATALOG).unwrap();
    let names: Vec<String> = serde_json::from_value(catalog["hidden"].clone()).unwrap();
    assert_eq!(names.len(), 4);
    let tools = catalog["tools"].as_array().unwrap();
    let first = tools.iter().find(|tool| tool["name"] == names[0]).unwrap();
    let fields = first["inputSchema"]["properties"].as_object().unwrap();
    let kind = fields.iter().find(|(_, field)| field["maximum"] == 7);
    let kind = kind.unwrap().0.clone();
    Log { names, kind }
});
impl Log {
    pub(super) fn tool(&self, verb: &str) -> &str {
        let name = self.names.iter().find(|name| name.starts_with(verb));
        name.unwrap()
    }
    /// The stored answers only say that it is the private log.
    pub(super) fn hide(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for name in &self.names {
            let verb = name.split('_').next().unwrap();
            text = text.replace(name, &format!("{verb}_<private log>"));
        }
        text.replace(&self.kind, "<kind>")
    }
}

/// The time at which the requests began. What has a later one is new.
static BEGAN: OnceLock<DateTime<Utc>> = OnceLock::new();

/// Whether it is the day of some zone at the moment.
fn today(day: &str) -> bool {
    let near = |day: NaiveDate| (day - Utc::now().date_naive()).num_days().abs() <= 1;
    day.parse().is_ok_and(near)
}

/// Times and days of this run get a name. Those of the fixture with a fixed distance to
/// the newest batch get the form that `Names` knows.
fn moment(text: &str) -> Option<String> {
    if text.len() == 10 {
        return today(text).then(|| "<today>".into());
    }
    let (at, local) = match DateTime::parse_from_rfc3339(text) {
        Ok(at) => (at.to_utc(), at.offset().local_minus_utc() != 0),
        Err(_) => {
            let format = "%Y-%m-%dT%H:%M:%S%.f";
            let at = NaiveDateTime::parse_from_str(text, format).ok()?;
            (at.and_utc(), false)
        }
    };
    // A day alone is kept as its noon.
    if at.time() == NaiveTime::from_hms_opt(12, 0, 0).unwrap() && today(&text[..10]) {
        return Some("<today> at noon".into());
    }
    let began = *BEGAN.get().unwrap();
    if at >= began && at <= Utc::now() {
        return Some("<now>".into());
    }
    // What ends later does so after a whole number of five minutes.
    let later = (at - Utc::now()).as_seconds_f64() / 300.;
    if (0.0..288.).contains(&later) {
        return Some(format!("<now +{} min>", later.round() * 5.));
    }
    if at < began - Days::new(90) || at > began {
        return None;
    }
    let local = if local { " in the zone" } else { "" };
    let at = at.to_rfc3339_opts(SecondsFormat::Millis, true);
    Some(format!("{at}{local}"))
}

/// Only these fields of an answer.
fn keep(value: &mut Value, fields: &[&str]) {
    if let Some(all) = value.as_object_mut() {
        all.retain(|name, _| fields.contains(&name.as_str()));
    }
}

fn prepare(body: &mut Value) {
    // A tool answers with a text. Its data comes after a line of its own, between two
    // marks that are new each time.
    if let Some(text) = body.pointer_mut("/result/content/0/text") {
        static DATA: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?s)^(.*)\nData:\n[^{]*(\{.*\})[^}]*$").unwrap());
        static LOCAL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(\d{4}-\d\d-\d\d) \d\d:\d\d").unwrap());
        let whole = text.as_str().unwrap().to_owned();
        if let Some(found) = DATA.captures(&whole) {
            let told = LOCAL.replace(&found[1], |local: &Captures| {
                if today(&local[1]) {
                    "<today> <time>".to_owned()
                } else {
                    local[0].to_owned()
                }
            });
            let data: Value = serde_json::from_str(&found[2]).unwrap();
            *text = json!({"told":told,"data":data});
        }
    }
    health_only(body);
    each(body);
}

/// Where a page combines features, leave only what comes from health.
fn health_only(body: &mut Value) {
    let has = |name: &str| body.get(name).is_some();
    if has("days") && has("today") {
        // The week.
        for day in body["days"].as_array_mut().unwrap() {
            keep(day, &["date", "whoop", "privateCounter"]);
        }
        keep(
            &mut body["summary"],
            &["recovery", "averageRecoveryPercent"],
        );
        keep(&mut body["connections"], &["whoop"]);
        keep(body, &["days", "summary", "connections", "timeZone"]);
    } else if has("activity") || has("exercises") {
        // A workout has the day on which it was.
        keep(body, &["whoop"]);
    } else if has("features") {
        keep(&mut body["units"], &["temperature"]);
        keep(body, &["units"]);
    } else if has("weather") {
        keep(body, &["weather"]);
    } else if let Some(items) = body.get_mut("items").and_then(Value::as_array_mut) {
        // Workouts, in a list or on the feed.
        for item in items {
            if item.get("sport").is_some() {
                keep(item, &["id", "whoop"]);
            } else if item.get("content").is_some() {
                keep(&mut item["content"], &["workoutId", "whoop"]);
                keep(item, &["id", "content"]);
            }
        }
    }
}

fn each(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let Some(name) = moment(text) {
                *text = name;
            } else if text.contains("X-Amz-Signature=") {
                *text = without_upload_day(&signed_address(text));
            }
            *text = LOG.hide(text);
        }
        Value::Array(items) => items.iter_mut().for_each(each),
        Value::Object(fields) => {
            // The time of an entry of today.
            if fields
                .get("localDate")
                .and_then(Value::as_str)
                .is_some_and(today)
            {
                fields["localTime"] = json!("<time>");
            }
            // That of a check-in without a day has the day that it got.
            if let Some(Value::String(hash)) = fields.get_mut("request_hash")
                && (-1..=1).any(|days| *hash == hash_without_a_day(days))
            {
                *hash = "<hash with today>".into();
            }
            let all = std::mem::take(fields).into_iter();
            *fields = all
                .map(|(name, mut item)| {
                    // It names what it counts.
                    if name == "privateCounter" && item["label"].is_string() {
                        item["label"] = json!("<private log>");
                    }
                    each(&mut item);
                    (LOG.hide(&name), item)
                })
                .collect::<Map<_, _>>();
        }
        _ => {}
    }
}

/// The path of a new file has the day on which the phone asked for the address.
fn without_upload_day(address: &str) -> String {
    static DAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/(\d{4})/(\d\d)/(\d\d)/").unwrap());
    let named = |found: &Captures| {
        let near = today(&format!("{}-{}-{}", &found[1], &found[2], &found[3]));
        if near { "/<today>/" } else { &found[0] }.to_owned()
    };
    DAY.replace_all(address, named).into_owned()
}

/// The hash of the third check-in by a tool, which leaves out the day, on a day so far from now.
fn hash_without_a_day(days: i64) -> String {
    let day = Utc::now().date_naive() + chrono::TimeDelta::days(days);
    let sent = format!(
        r#"{{"measurements":[{{"kind":"custom","name":"ärmel","unit":"x","value":1.25}},{{"kind":"weight","name":"Weight","unit":"kg","value":77}},{{"kind":"length","name":"Zeh","unit":"cm","value":5}}],"notes":null,"recordedOn":"{day}"}}"#
    );
    hex::encode(Sha256::digest(sent))
}

/// The digit that an account has in all its ids.
fn digit(person: &Person<'_>) -> u8 {
    match person.id {
        "health-full" => 1,
        "health-ended" => 2,
        "health-empty" => 3,
        "health-friend" => 4,
        _ => 5,
    }
}

/// A run of the requests.
struct Run<'a> {
    answers: Answers<'a>,
    auth: &'a PgPool,
    /// The connection of the phone that each account has at the moment.
    phones: Vec<String>,
}
impl<'a> Run<'a> {
    fn fill(&self, person: &Person<'_>, text: &str) -> String {
        let place = self.answers.people.iter().position(|p| p.id == person.id);
        text.replace("MINE", &format!("b5{}", digit(person)))
            .replace("FULL", "b51")
            .replace("CONNECTION", &self.phones[place.unwrap()])
    }

    async fn find_phones(&mut self) {
        for (place, person) in self.answers.people.iter().enumerate() {
            let request = person.get(Way::App, "apple-health");
            let phone: Value = request.send().await.unwrap().json().await.unwrap();
            let id = phone["connectionId"].as_str().unwrap_or("none");
            self.phones[place] = id.to_owned();
        }
    }

    /// Everybody sends each change before the next one, and the owner comes last.
    async fn writes(&mut self, writes: Vec<Write>) {
        for (way, method, path, key, sent) in writes {
            for person in self.answers.people {
                let body = serde_json::from_str(&self.fill(person, &sent.to_string())).unwrap();
                let request = person.send(way, method.clone(), &self.fill(person, path), body);
                let mut request = request.build().unwrap();
                request.headers_mut().remove("idempotency-key");
                if let Some(key) = key {
                    let key = format!("b5000000-0000-4000-8000-0000000000{key:02}");
                    let key = key.parse().unwrap();
                    request.headers_mut().insert("idempotency-key", key);
                }
                let request = RequestBuilder::from_parts(person.client.clone(), request);
                let key = key.map_or("no key".into(), |key| format!("key {key}"));
                let url = Answers::url(way, path);
                let name = format!("{} {method} {url} {sent} ({key})", person.id);
                self.answers.add(name, request).await;
            }
            if path == "apple-health" {
                self.find_phones().await;
            }
        }
    }

    /// The WHOOP days on the website and in the app, after this happened.
    async fn whoop(&mut self, person: &Person<'_>, what: &str) {
        for (way, path) in [
            (Way::Web, "health/whoop"),
            (Way::App, "health/days?limit=1"),
        ] {
            let url = Answers::url(way, path);
            let name = format!("{} GET {url} after: {what}", person.id);
            self.answers.add(name, person.get(way, path)).await;
        }
    }

    /// The counter of the private log on the dashboard. Only today has a fixed name.
    async fn counter(&mut self) {
        let id = "b5000000-0000-4000-8000-000000000001";
        for sent in [
            json!({"action":"log","requestId":id}),
            json!({"action":"log","requestId":id}),
            json!({"action":"undo","requestId":id}),
            json!({"action":"undo","requestId":id}),
            json!({"action":"log","requestId":"one"}),
            json!({"action":"other","requestId":id}),
            json!({"action":"log"}),
            json!({"action":"log","requestId":id,"more":1}),
        ] {
            self.writes(vec![(Way::Web, Method::POST, "training-week", None, sent)])
                .await;
            for person in self.answers.people {
                let week = person.get(Way::Web, "training-week").send().await.unwrap();
                let week: Value = week.json().await.unwrap();
                let days = week["days"].as_array().unwrap();
                let today = days.iter().find(|day| day["isToday"] == true).unwrap();
                let mut counter = json!({"privateCounter":today.get("privateCounter")});
                if let Some(time) = counter.pointer_mut("/privateCounter/lastTime")
                    && time.is_string()
                {
                    *time = json!("<time>");
                }
                each(&mut counter);
                let name = format!("{} counts", person.id);
                let found = json!({"request":name,"body":counter});
                self.answers.found.push(found);
            }
        }
    }

    /// What the changes left in the tables, without what is the same for everybody.
    async fn rows(&mut self, after: &str, zone: Option<&str>, tables: &[&str]) {
        for person in self.answers.people {
            let query = sqlx::query_scalar::<_, Value>("SELECT health_test.rows($1,$2)");
            let query = query.bind(person.id).bind(zone);
            let mut rows = query.fetch_one(self.auth).await.unwrap();
            keep(&mut rows, tables);
            each(&mut rows);
            // Nothing promises an order. An id that no answer had does not say which row
            // it is.
            for table in rows.as_object_mut().unwrap().values_mut() {
                let names = &self.answers.names;
                let order = |row: &Value| {
                    let mut row = row.clone();
                    for field in ["id", "entry_id", "file_id"] {
                        let Some(id) = row[field].as_str() else {
                            continue;
                        };
                        if !FIXTURE.contains(id) {
                            row[field] = json!(names.new.get(&id.parse().unwrap()));
                        }
                    }
                    row.to_string()
                };
                table.as_array_mut().unwrap().sort_by_cached_key(order);
                self.answers.names.replace(table);
            }
            let name = format!("{} has {after}", person.id);
            self.answers.found.push(json!({"request":name,"body":rows}));
        }
    }

    async fn tools(&mut self, log: &Log) {
        let mut theirs = json!("b5000000-0000-4000-8000-000000000000");
        for person in self.answers.people {
            let bearer = grant(person, "read write").await;
            // Those that this account made.
            let mut entries: Vec<Uuid> = vec![];
            for (name, sent) in tools(log) {
                let told = format!("{} {name} {sent}", person.id);
                let mut sent = sent;
                if sent["entryId"] == "THEIRS" {
                    sent["entryId"] = theirs.clone();
                } else if let (Some(id), Some(_)) = (entries.first(), sent.get("entryId")) {
                    sent["entryId"] = json!(id);
                }
                let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
                    "params":{"name":name,"arguments":sent}});
                let request = person.client.post(format!("{URL}/mcp"));
                let request = request
                    .header("accept", "application/json, text/event-stream")
                    .bearer_auth(&bearer)
                    .json(&call);
                self.answers.add(log.hide(&told), request).await;
                let reply = self.answers.found.last().unwrap();
                let made = reply.pointer("/body/result/content/0/text/data/entry/id");
                if let Some(made) = made {
                    let mut new = self.answers.names.new.iter();
                    let (id, _) = new.find(|(_, n)| *made == format!("<id {n}>")).unwrap();
                    if !entries.contains(id) {
                        entries.push(*id);
                    }
                }
            }
            // The first one is deleted by now.
            if let Some(entry) = entries.last() {
                theirs = json!(entry);
            }
        }
    }

    /// A token on the website, a cookie in the app, and a page from elsewhere. The phone is
    /// connected, and the rows after these requests show that nothing changed.
    async fn other_sign_in(&mut self, person: &Person<'_>) {
        let site = "/api/integrations/apple-health";
        let app = "/api/v1/apple-health";
        let health = "/api/v1/health";
        let check_ins = "/api/v1/fitness/body-check-ins";
        for (who, method, url) in [
            ("token", Method::GET, site.to_owned()),
            ("token", Method::DELETE, site.to_owned()),
            ("elsewhere", Method::DELETE, site.to_owned()),
            ("cookie", Method::GET, app.to_owned()),
            ("cookie", Method::PUT, app.to_owned()),
            ("cookie", Method::DELETE, app.to_owned()),
            ("cookie", Method::POST, format!("{app}/batches")),
            ("token", Method::GET, "/api/health/whoop".to_owned()),
            ("cookie", Method::GET, format!("{health}/days")),
            ("cookie", Method::GET, format!("{health}/days/2025-02-17")),
            ("cookie", Method::GET, format!("{health}/statistics")),
            ("cookie", Method::GET, check_ins.to_owned()),
            ("cookie", Method::GET, format!("{check_ins}/one")),
        ] {
            let name = format!("{who} {method} {url}");
            let request = person.client.request(method, format!("{URL}{url}"));
            let request = match who {
                "token" => request.bearer_auth(&person.token),
                _ => request.header("cookie", &person.cookie),
            };
            let origin = match who {
                "elsewhere" => "https://elsewhere.example",
                _ => ORIGIN,
            };
            let request = request.header("origin", origin).json(&json!({}));
            self.answers.add(name, request).await;
        }
    }

    /// The WHOOP days and the check-ins in the app, on a server that lacks something.
    async fn on_server(&mut self, which: &str) {
        // The next one has photos.
        let cursor = check_in_cursor("2025-02-02", 9);
        for path in SERVERS {
            for person in self.answers.people {
                let name = format!("{} GET {} {which}", person.id, Answers::url(Way::App, path));
                let path = path.replace("FULL", "b51");
                let request = person.get(Way::App, &path.replace("CHECK", &cursor));
                self.answers.add(name, request).await;
            }
        }
    }

    /// Accounts with the same answer to one request share it.
    fn share(&mut self) {
        let mut shared: Vec<Value> = vec![];
        for mut answer in std::mem::take(&mut self.answers.found) {
            let request = answer["request"].take();
            let (who, what) = request.as_str().unwrap().split_once(' ').unwrap();
            let who = who.trim_start_matches("health-");
            if let Some(last) = shared.last_mut() {
                let before = last["request"].take();
                let before = before.as_str().unwrap();
                // A list of accounts has no space in it.
                let (all, same) = before.split_once(' ').unwrap();
                if same == what && *last == answer && !all.split(',').any(|one| one == who) {
                    last["request"] = json!(format!("{all},{who} {what}"));
                    continue;
                }
                last["request"] = json!(before);
            }
            answer["request"] = json!(format!("{who} {what}"));
            shared.push(answer);
        }
        self.answers.found = shared;
    }

    /// Nobody else may see anything of the first account.
    fn nobody_sees_full(&self) {
        let noun = LOG.names[0].split_once('_').unwrap().1;
        let word = noun.split('_').next().unwrap();
        let all = json!(self.answers.found).to_string().to_lowercase();
        assert!(!all.contains(word), "An answer names the private log.");
        for answer in &self.answers.found {
            let request = answer["request"].as_str().unwrap();
            if request.starts_with("health-full") {
                continue;
            }
            let body = answer["body"].to_string();
            assert!(!body.contains("Full"), "{request}: {body}");
            for id in [
                "b511", "b512", "b513", "b514", "b515", "b516", "b518", "b519", "b51a", "b51b",
            ] {
                assert!(!body.contains(id), "{request}: {body}");
            }
        }
    }
}

/// The time of the newest batch, from which the fixture counts every other one.
async fn newest(full: &Person<'_>) -> DateTime<Utc> {
    let request = full.get(Way::App, "apple-health");
    let phone: Value = request.send().await.unwrap().json().await.unwrap();
    phone["lastBatchAt"].as_str().unwrap().parse().unwrap()
}

/// What the server asked others for.
type Asked = Arc<Mutex<Vec<Value>>>;

/// For the weather and the places, and the proxy for every other request.
async fn others() -> (String, Asked) {
    let asked = Asked::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(other).with_state(asked.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, asked)
}

/// Only what `SKY` asks for gets an answer. The numbers show the place.
async fn other(State(asked): State<Asked>, request: Request) -> Response {
    let (method, uri) = (request.method(), request.uri());
    let address = uri.to_string();
    let address = address.trim_start_matches('/').split('?').next().unwrap();
    let query = url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes());
    let query: BTreeMap<_, _> = query.into_owned().collect();
    let today = Utc::now().date_naive();
    let named = query.iter().map(|(name, value)| {
        let day = value
            .parse::<NaiveDate>()
            .map(|day| (day - today).num_days());
        let value = match day {
            Ok(0) => "<today>".to_owned(),
            Ok(1) => "<tomorrow>".to_owned(),
            _ => value.clone(),
        };
        (name.clone(), json!(value))
    });
    let named: Map<String, Value> = named.collect();
    asked
        .lock()
        .unwrap()
        .push(json!({"request":format!("{method} {address}"),"query":named}));

    if query.get("name").is_some_and(|name| name == "Quiet Bay") {
        return Json(json!({"results":[
            {"id":1,"name":" Quiet Bay ","admin1":"Quiet Bay","country":"Norway","latitude":60.449,"longitude":-5.05},
            {"id":2,"name":"Bay","latitude":0,"longitude":180},
            {"id":3,"name":"Nowhere","latitude":91,"longitude":1},
        ]}))
        .into_response();
    }
    let day = |name| query.get(name)?.parse::<NaiveDate>().ok();
    let (Some(start), Some(end)) = (day("start_date"), day("end_date")) else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    match start.to_string().as_str() {
        "2025-02-05" | "2025-02-15" => {}
        "2025-01-25" => tokio::time::sleep(Duration::from_secs(5)).await,
        _ if start == today + Days::new(1) => {}
        _ => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
    // A day more on both ends than was asked for.
    let days = (start - Days::new(1)).iter_days();
    let days: Vec<_> = days.take_while(|day| *day <= end + Days::new(1)).collect();
    let number = |name: &str| query[name].parse::<f64>().unwrap();
    let all = |value: f64| vec![value; days.len()];
    Json(json!({"utc_offset_seconds":0,"daily":{
        "time":days,"weather_code":all(2.6),"temperature_2m_max":all(number("latitude")),
        "temperature_2m_min":all(number("longitude")),"precipitation_sum":all(0.5)}}))
    .into_response()
}

/// What everybody also asks a server that can not save, and one without background jobs.
const SERVERS: &[&str] = &[
    "health/days?limit=1",
    "health/days?limit=0",
    "health/days/2025-02-17",
    "health/days/2025-2-17",
    "health/statistics?interval=month&to=2025-03-31",
    "health/statistics?interval=year",
    "fitness/body-check-ins?limit=2&cursor=CHECK",
    "fitness/body-check-ins?limit=0",
    "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000007",
    "fitness/body-check-ins/FULL30000-0000-4000-8000-000000000011",
    "fitness/body-check-ins/one",
];

/// What needs an answer from outside. After a failure the server waits a minute before it
/// asks for the same days again.
const SKY: &[(Way, &str)] = &[
    // Days are missing in both places, and the second time none is.
    (Way::Web, "weather?start=2025-02-05&end=2025-02-15"),
    (Way::Web, "weather?start=2025-02-05&end=2025-02-15"),
    (Way::Web, "weather?start=TOMORROW&end=TOMORROW"),
    // The service refuses. The page shows the reading that is old, if there is one.
    (Way::Web, "weather?start=2025-01-20&end=2025-01-21"),
    (Way::Web, "weather?start=2025-01-20&end=2025-01-21"),
    (Way::Web, "weather?start=2025-02-16&end=2025-02-17"),
    (Way::Web, "weather/places?q=%20Quiet%20Bay"),
    (Way::Web, "weather/places?q=Another"),
    (Way::App, "settings/weather/places?q=Quiet%20Bay"),
    (Way::App, "settings/weather/places?q=Another"),
];
/// The answer comes only after the page has given up waiting for it.
const SLOW: (Way, &str) = (Way::Web, "weather?start=2025-01-25&end=2025-01-25");

/// What the server asked others for since the last time. Two accounts may do so in either
/// order.
fn outside(asked: &Asked) -> Value {
    let mut asked = std::mem::take(&mut *asked.lock().unwrap());
    asked.sort_by_cached_key(Value::to_string);
    json!({"request":"outside asked","body":asked})
}

/// The last sync of WHOOP failed for this reason, or went well.
async fn whoop_failed(auth: &PgPool, person: &Person<'_>, reason: Option<&str>) {
    let fail = sqlx::query("SELECT health_test.whoop_failed($1,$2)");
    let fail = fail.bind(person.id).bind(reason);
    fail.execute(auth).await.unwrap();
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    // Every zone here begins its day at a full hour, and no day may end meanwhile.
    while Utc::now().minute() == 59 {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    BEGAN.set(Utc::now()).unwrap();
    let (proxy, asked) = others().await;
    let client = &super::client();
    let sign_ins = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let start = || start_behind(client, &sign_ins, false, Some(&proxy));
    let server = start().await;
    let auth = &PgPool::connect(&sign_ins).await.unwrap();
    let mut people = vec![];
    for id in [
        "health-friend",
        "health-stranger",
        "health-empty",
        "health-ended",
        "health-full",
    ] {
        people.push(Person::sign_in(client, auth, id, 1).await);
    }
    let everybody: Vec<&Person> = people.iter().collect();
    let full = &everybody[4..];
    let newest = newest(full[0]).await;
    let mut run = Run {
        answers: Answers::new(client, &everybody, newest, &FIXTURE, prepare),
        auth,
        phones: vec![String::new(); 5],
    };
    run.find_phones().await;

    let fill = |path: &str| {
        let chart = "from=2025-02-16T05:00:00Z&to=2025-02-21T04:59:59Z&tz=America%2FNew_York";
        let today = Utc::now().date_naive();
        path.replace("TODAY", &today.to_string())
            .replace("TOMORROW", &(today + Days::new(1)).to_string())
            .replace("FULL", "b51")
            .replace("CHART", chart)
            .replace("DAY", "WyJoZWFsdGgtZGF5cyIsIjIwMjUtMDItMTgiXQ")
            .replace("CHECK", &check_in_cursor("2025-01-20", 6))
    };
    asked.lock().unwrap().clear();
    run.answers.reads(READS, fill).await;
    run.answers.found.push(outside(&asked));
    run.answers.people = full;
    for read in SKY {
        run.answers.reads(&[*read], fill).await;
        run.answers.found.push(outside(&asked));
    }
    run.answers.reads(&[SLOW], fill).await;
    run.answers.found.push(outside(&asked));
    // It is stored later. Look for it in the database, not on the page: a page that finds the day
    // missing just before that, and looks who asked for it just after, asks a second time.
    let late = Instant::now() + Duration::from_secs(30);
    let there = "SELECT health_test.has_weather('2025-01-25')";
    while !sqlx::query_scalar::<_, bool>(there)
        .fetch_one(auth)
        .await
        .unwrap()
    {
        assert!(Instant::now() < late, "the slow answer is not stored");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    run.answers.reads(&[SLOW], fill).await;
    assert_eq!(outside(&asked)["body"], json!([]), "the day is there");
    run.answers.reads(REFUSED, fill).await;
    run.answers.reads(MORE, fill).await;

    // The page shows the days that it has, if any, and says what the app says.
    let (stranger, empty) = (everybody[1], everybody[2]);
    for reason in ["HTTP 503", "HTTP 401", "unknown"] {
        whoop_failed(auth, stranger, Some(reason)).await;
        run.whoop(stranger, reason).await;
    }
    whoop_failed(auth, stranger, None).await;
    let without_days = "SELECT health_test.whoop_without_days($1)";
    let connect = sqlx::query(without_days).bind(true);
    connect.execute(auth).await.unwrap();
    run.whoop(empty, "no good sync").await;
    let disconnect = sqlx::query(without_days).bind(false);
    disconnect.execute(auth).await.unwrap();
    run.answers.people = &everybody;

    run.tools(&LOG).await;
    run.counter().await;
    for (zone, changes) in weather() {
        run.writes(changes).await;
        let tables = ["weather_locations", "user_preferences"];
        run.rows("after a place", zone, &tables).await;
        // The website has no key.
        let clear = (
            Way::Web,
            Method::DELETE,
            "settings/weather",
            None,
            Value::Null,
        );
        run.writes(vec![clear]).await;
    }
    run.writes(no_weather()).await;
    run.writes(check_ins()).await;
    let tables = [
        "fitness_progress_entries",
        "fitness_progress_measurements",
        "fitness_progress_photos",
        "muse_measurement_requests",
        "storage_erasures",
    ];
    run.rows("after the check-ins", None, &tables).await;
    // In place of the worker that reads the calendars after a change.
    let worker = {
        let auth = auth.clone();
        tokio::spawn(async move {
            let one = |answer: &'static str| {
                let query = sqlx::query_scalar::<_, bool>("SELECT health_test.calendar($1)");
                query.bind(answer)
            };
            // The second one fails, which the page says.
            for answer in ["ok", "failed"] {
                while !one(answer).fetch_one(&auth).await.unwrap() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        })
    };
    run.writes(calendars()).await;
    worker.abort();
    let tables_of_calendars = ["calendar_sources", "calendar_events"];
    run.rows("after the calendars", None, &tables_of_calendars)
        .await;
    run.writes(phone()).await;
    // The server counts requests without a sign-in, and a new one starts from zero.
    drop(server);
    let server = start().await;
    run.other_sign_in(full[0]).await;
    let tables = [
        "apple_health_connections",
        "apple_health_streams",
        "apple_health_samples",
    ];
    run.rows("after the phone", None, &tables).await;
    run.writes(phone_ends()).await;
    run.rows("after the phone ended", None, &tables).await;

    for (method, url) in [
        (Method::GET, "/api/calendar/events"),
        (Method::GET, "/api/training-week"),
        (Method::GET, "/api/v1/health/days"),
        (Method::GET, "/api/v1/health/statistics"),
        (Method::GET, "/api/v1/training-week"),
        (Method::POST, "/api/training-week"),
        (Method::PUT, "/api/settings/weather"),
        (Method::DELETE, "/api/settings/weather"),
        (Method::PUT, "/api/integrations/google-calendar/calendars"),
        (Method::DELETE, "/api/integrations/apple-health"),
        (Method::POST, "/api/fitness/progress"),
        (Method::DELETE, "/api/fitness/progress/one"),
        (Method::PUT, "/api/v1/settings/weather/place"),
        (Method::DELETE, "/api/v1/settings/weather/place"),
        (Method::PUT, "/api/v1/apple-health"),
        (Method::DELETE, "/api/v1/apple-health"),
        (Method::POST, "/api/v1/apple-health/batches"),
        (Method::POST, "/api/v1/fitness/body-check-ins"),
        (Method::PATCH, "/api/v1/fitness/body-check-ins/one"),
        (Method::DELETE, "/api/v1/fitness/body-check-ins/one"),
        (Method::POST, "/api/v1/fitness/photo-uploads"),
        (Method::POST, "/api/v1/fitness/photo-uploads/one/complete"),
    ] {
        let name = format!("nobody {method} {url}");
        let request = client.request(method, format!("{URL}{url}"));
        let request = request.header("origin", ORIGIN).json(&json!({}));
        run.answers.add(name, request).await;
    }

    drop(server);
    let paused = start_behind(client, &sign_ins, true, Some(&proxy)).await;
    run.on_server("without saving").await;
    let press = json!({"action":"log","requestId":"b5000000-0000-4000-8000-000000000001"});
    let request = full[0].send(Way::Web, Method::POST, "training-week", press);
    let name = "health-full POST /api/training-week without saving";
    run.answers.add(name.into(), request).await;
    whoop_failed(auth, stranger, Some("HTTP 503")).await;
    run.whoop(stranger, "HTTP 503, without saving").await;
    whoop_failed(auth, stranger, None).await;
    drop(paused);
    sqlx::query("SELECT social_test.workers_elsewhere()")
        .execute(auth)
        .await
        .unwrap();
    let off = [
        "KAMILLE_STANDALONE",
        "KAMILLE_RUST_JOBS",
        "KAMILLE_RUST_PICTURES",
    ];
    let off = off.map(|name| (name, "0"));
    let _server = start_with(client, &sign_ins, false, Some(&proxy), &off).await;
    run.on_server("without jobs").await;
    run.nobody_sees_full();
    run.share();
    assert_eq!(outside(&asked)["body"], json!([]));
    let stored = include_str!("health_answers.json");
    run.answers.compare("health", stored);
}

/// After this check-in of the first account. The sixth is the second of three with one time.
fn check_in_cursor(day: &str, n: u8) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let id = format!("b5130000-0000-4000-8000-{n:012}");
    let after = json!(["body-check-ins", format!("{day} 12:00:00.000000"), id]);
    URL_SAFE_NO_PAD.encode(after.to_string())
}
