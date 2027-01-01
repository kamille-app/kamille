//! Stored or sent data that is allowed and rare. Each once had no answer.
use super::{
    database,
    direct_answers::Setup,
    direct_sharing::{Person, Way, body},
};
use chrono::NaiveDate;
use reqwest::Method;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeMap;

/// The accounts of `unusual.sql`, with the zone that each has stored, the one that it
/// then sees, and one with the same clock that everybody knows.
const ZONES: [[&str; 4]; 11] = [
    [
        "odd-eastern",
        "US/Eastern",
        "US/Eastern",
        "America/New_York",
    ],
    ["odd-gmt", "GMT", "GMT", "UTC"],
    ["odd-japan", "Japan", "Japan", "Asia/Tokyo"],
    ["odd-est5edt", "EST5EDT", "EST5EDT", "America/New_York"],
    // PostgreSQL alone would leave out its summer time.
    ["odd-cet", "CET", "CET", "Europe/Brussels"],
    [
        "odd-calcutta",
        "Asia/Calcutta",
        "Asia/Calcutta",
        "Asia/Kolkata",
    ],
    // PostgreSQL alone would read it as west of Greenwich.
    ["odd-offset", "+05:30", "UTC", "UTC"],
    ["odd-unknown", "Mars/Base", "UTC", "UTC"],
    // Only PostgreSQL knows this one, and only some browsers the next.
    ["odd-factory", "Factory", "UTC", "UTC"],
    ["odd-new", "US/Pacific-New", "UTC", "UTC"],
    // As it always was, also how it is spelled.
    ["odd-oslo", "europe/oslo", "europe/oslo", "Europe/Oslo"],
];

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn unusual_data_has_an_answer() {
    let setup = Setup::new().await;
    let reader = PgPool::connect(&database("reader", "READER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    for [id, stored, shown, same] in ZONES {
        let person = Person::sign_in(&setup.client, &setup.auth, id, 0).await;
        println!("{stored}");
        stored_zone(&person, &reader, shown, same).await;
        match id {
            "odd-oslo" => {
                requested_zone(&person, &reader).await;
                long_search(&person).await;
            }
            "odd-eastern" | "odd-gmt" | "odd-japan" => bare_import(&person).await,
            _ => {}
        }
    }
    reader.close().await;
}

/// How many of the three runs are on each day in a zone, and the Monday of this week.
async fn days_in(reader: &PgPool, zone: &str) -> (BTreeMap<String, u64>, String) {
    let days: Vec<(NaiveDate, i64)> = sqlx::query_as(
        "SELECT (t::timestamptz AT TIME ZONE $1)::date, count(*)
           FROM unnest(ARRAY['2026-07-01 02:30Z','2026-07-01 15:30Z','2026-07-01 22:30Z']) t GROUP BY 1",
    )
    .bind(zone)
    .fetch_all(reader)
    .await
    .unwrap();
    let monday: NaiveDate =
        sqlx::query_scalar("SELECT date_trunc('week', now() AT TIME ZONE $1)::date")
            .bind(zone)
            .fetch_one(reader)
            .await
            .unwrap();
    let days = days.into_iter().map(|(day, n)| (day.to_string(), n as u64));
    (days.collect(), monday.to_string())
}

/// What a list of days has more than nothing of.
fn counted<'a>(days: &'a Value, date: &str, count: impl Fn(&'a Value) -> u64) -> Value {
    let days = days.as_array().unwrap().iter();
    let days = days.map(|day| (day[date].as_str().unwrap()[..10].to_owned(), count(day)));
    json!(days.filter(|(_, n)| *n > 0).collect::<BTreeMap<_, _>>())
}

async fn stored_zone(person: &Person<'_>, reader: &PgPool, shown: &str, same: &str) {
    let get = async |way, path: &str| body(person.get(way, path), 200).await;
    let length = |list: &Value| list.as_array().unwrap().len() as u64;
    let (days, monday) = days_in(reader, same).await;
    let days = json!(days);

    let week = get(Way::Web, "training-week?week=2026-06-29").await;
    assert_eq!(week["timeZone"], shown);
    let runs = counted(&week["days"], "date", |day| {
        length(&day["cardio"]["activities"])
    });
    assert_eq!(runs, days);
    let counter = |day: &Value| day["privateCounter"]["count"].as_u64().unwrap();
    assert_eq!(counted(&week["days"], "date", counter), days);
    let week = get(Way::App, "training-week?date=2026-06-29").await;
    assert_eq!(week["timeZone"], shown);
    assert_eq!(
        counted(&week["days"], "date", |day| length(&day["cardio"])),
        days
    );

    let range = "from=2026-06-29&to=2026-07-05";
    let path = format!("analytics/fitness/timeseries?{range}&view=cardio");
    let points = get(Way::Web, &path).await;
    let workouts = |day: &Value| day["workouts"].as_u64().unwrap();
    assert_eq!(counted(&points, "ts", workouts), days);
    get(Way::Web, &format!("analytics/areas?{range}&area=nutrition")).await;

    let goals = get(Way::Web, "weekly-goals").await;
    let shown = goals["week"].clone();
    let change = json!({"goal":"food","target":5});
    let goals = body(
        person.send(Way::Web, Method::PATCH, "weekly-goals", change),
        200,
    )
    .await;
    assert_eq!(goals["goals"]["food"]["target"], 5);
    // A new week can begin there between two of these.
    let mondays = [monday, days_in(reader, same).await.1];
    for week in [&shown, &goals["week"]] {
        assert!(mondays.iter().any(|monday| week == monday), "{week}");
    }

    let github = get(Way::Web, "integrations/github/activity").await;
    assert_eq!(github["connected"], true);

    get(Way::Web, "nutrition/strategy?today=2026-07-05").await;
    for query in ["", "?timeZone=UTC"] {
        let path = format!("nutrition/plan{query}");
        let plan = get(Way::App, &path).await;
        assert_eq!(plan["program"]["mode"], "coached");
        // What is saved is also shown.
        let change = json!({"goal":{"type":"lose","ratePercentPerWeek":0.5,"targetWeightKg":65}});
        let plan = body(person.send(Way::App, Method::PATCH, &path, change), 200).await;
        assert_eq!(plan["goal"]["ratePercentPerWeek"], 0.5);
        let burned = get(Way::App, &format!("nutrition/expenditure{query}")).await;
        assert!(burned["current"]["expenditureKcal"].is_number(), "{burned}");
    }
}

/// The website passes over a zone that it does not know, for the stored one. The app says
/// that it is wrong, on every route.
async fn requested_zone(person: &Person<'_>, reader: &PgPool) {
    let oslo = json!(days_in(reader, "Europe/Oslo").await.0);
    let tokyo = json!(days_in(reader, "Asia/Tokyo").await.0);
    for (sent, shown, days) in [
        ("Japan", "Japan", &tokyo),
        ("Mars/Base", "europe/oslo", &oslo),
        ("Factory", "europe/oslo", &oslo),
        ("%2B05:30", "europe/oslo", &oslo),
    ] {
        let path = format!("training-week?week=2026-06-29&timeZone={sent}");
        let week = body(person.get(Way::Web, &path), 200).await;
        assert_eq!(week["timeZone"], shown);
        let path = "analytics/fitness/timeseries?from=2026-06-29&to=2026-07-05&view=cardio";
        let points = body(person.get(Way::Web, &format!("{path}&tz={sent}")), 200).await;
        let workouts = |day: &Value| day["workouts"].as_u64().unwrap();
        assert_eq!(&counted(&points, "ts", workouts), days, "{sent}");
    }
    for path in ["training-week", "nutrition/plan", "nutrition/expenditure"] {
        for sent in ["Mars/Base", "Factory", "%2B05:30"] {
            let no = body(
                person.get(Way::App, &format!("{path}?timeZone={sent}")),
                422,
            )
            .await;
            assert_eq!(
                no["error"]["issues"][0]["path"], "timeZone",
                "{path} {sent}"
            );
        }
    }
    let change = json!({"currentWeightKg":71});
    let path = "nutrition/plan?timeZone=Mars/Base";
    let no = body(person.send(Way::App, Method::PATCH, path, change), 422).await;
    assert_eq!(no["error"]["issues"][0]["path"], "timeZone");
}

/// The 60th character of a search is half of a flower.
async fn long_search(person: &Person<'_>) {
    let query = format!("{}%F0%9F%8C%B7", "x".repeat(59));
    let found = body(
        person.get(Way::Web, &format!("social/search?q={query}")),
        200,
    )
    .await;
    assert_eq!(found, json!({"people":[]}));
    let found = body(person.get(Way::App, &format!("people?q={query}")), 200).await;
    assert_eq!(found, json!({"items":[],"nextCursor":null}));
}

/// What an import lacks counts as 0 in the app, as in the progress on the website.
async fn bare_import(person: &Person<'_>) {
    let (number, status, done, total, new) = match person.id {
        "odd-eastern" => (1, "running", 0, 0, 0),
        "odd-gmt" => (2, "ready", 0, 0, 1),
        _ => (3, "done", 0, 4, 3),
    };
    let id = format!("0dd20000-0000-4000-8000-{number:012}");
    let web = body(person.get(Way::Web, &format!("reading/imports/{id}")), 200).await;
    assert_eq!(web["progress"]["done"], 0);
    assert_eq!(web["progress"]["total"], 0);
    let app = body(person.get(Way::App, &format!("books/imports/{id}")), 200).await;
    assert_eq!(app["status"], status);
    assert_eq!(app["progress"], json!({"done":done,"total":total}));
    assert_eq!(app["counts"]["new"], new);
    assert_eq!(app["counts"]["alreadyAdded"], 0);
    if status == "done" {
        assert_eq!(app["result"]["addedCount"], 3);
        assert_eq!(app["result"]["failedCount"], 0);
    } else {
        let current = body(person.get(Way::App, "books/imports/current"), 200).await;
        assert_eq!(current["import"], app);
    }
}
