//! Stored or sent data that is allowed and rare. Each once had no answer.
use super::{
    URL, database,
    direct_answers::Setup,
    direct_sharing::{Person, Way, body},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::NaiveDate;
use reqwest::Method;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeMap;

/// The accounts of `unusual.sql`, with the zone that each has stored, the one that it
/// then sees, and one with the same clock that everybody knows.
const ZONES: [[&str; 4]; 14] = [
    [
        "odd-eastern",
        "US/Eastern",
        "US/Eastern",
        "America/New_York",
    ],
    ["odd-gmt", "GMT", "GMT", "UTC"],
    ["odd-japan", "Japan", "Japan", "Asia/Tokyo"],
    ["odd-est5edt", "EST5EDT", "EST5EDT", "America/New_York"],
    // PostgreSQL alone would leave out the summer time of these four.
    ["odd-cet", "CET", "CET", "Europe/Brussels"],
    ["odd-met", "MET", "MET", "Europe/Brussels"],
    ["odd-eet", "EET", "EET", "Europe/Athens"],
    ["odd-wet", "WET", "WET", "Europe/Lisbon"],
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
        typed_time(&person, &reader, stored, shown, same).await;
        match id {
            "odd-oslo" => {
                requested_zone(&person, &reader).await;
                long_search(&person).await;
                same_names(&person).await;
                odd_comments(&person).await;
                // This changes the stored zone, so it comes last.
                saved_zone(&person).await;
            }
            "odd-cet" => {
                assistant(&person).await;
                due_zone(&person).await;
            }
            "odd-eastern" | "odd-gmt" | "odd-japan" => bare_import(&person).await,
            _ => {}
        }
    }
    reader.close().await;
    let person = Person::sign_in(&setup.client, &setup.auth, "odd-together", 0).await;
    together(&person).await;
    one_start(&person).await;
    let person = Person::sign_in(&setup.client, &setup.auth, "odd-notes", 0).await;
    long_notes(&person).await;
    same_exercises(&person).await;
    let person = Person::sign_in(&setup.client, &setup.auth, "odd-content", 0).await;
    unreadable_workout(&person).await;
}

/// A running workout shows at most 4,000 units of its notes, and no half of a character.
async fn long_notes(person: &Person<'_>) {
    let app = body(person.get(Way::App, "fitness/live-workout"), 200).await;
    assert_eq!(app["workout"]["title"], "Now");
    assert_eq!(app["workout"]["notes"], "n".repeat(3999));
}

async fn unreadable_workout(person: &Person<'_>) {
    let app = body(person.get(Way::App, "fitness/live-workout"), 409).await;
    assert_eq!(app["error"]["code"], "conflict");
    assert_eq!(app["error"]["message"], "Could not load this workout.");
    let web = body(person.get(Way::Web, "fitness/live"), 409).await;
    assert_eq!(web["error"], "Could not load this workout");
}

/// Exercises of one workout whose names differ only in case have one order on the website.
async fn same_exercises(person: &Person<'_>) {
    let web = body(person.get(Way::Web, "fitness/exercises"), 200).await;
    let list = web["exercises"].as_array().unwrap();
    let found: Vec<_> = list.iter().map(|e| e["name"].as_str().unwrap()).collect();
    let expected = [
        "Samecurl", "sAmecurl", "saMecurl", "samEcurl", "sameCurl", "samecUrl", "samecuRl",
        "samecurL",
    ];
    assert_eq!(found, expected);
}

/// A winter week, those with the clock changes in America and in Europe, the ones after
/// them, and a summer week.
const WEEKS: [&str; 6] = [
    "2026-01-12",
    "2026-03-02",
    "2026-03-09",
    "2026-03-23",
    "2026-03-30",
    "2026-06-29",
];

/// How many of the runs are on each day in a zone, and the Monday of this week.
async fn days_in(reader: &PgPool, zone: &str) -> (BTreeMap<String, u64>, String) {
    let days: Vec<(NaiveDate, i64)> = sqlx::query_as(
        "SELECT ((start_time AT TIME ZONE 'UTC') AT TIME ZONE $1)::date, count(*)
           FROM activities WHERE user_id='odd-oslo' AND sport='run' GROUP BY 1",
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

/// Those days that are in a week.
fn within(days: &BTreeMap<String, u64>, monday: &str) -> Value {
    let from: NaiveDate = monday.parse().unwrap();
    let to = (from + chrono::Days::new(7)).to_string();
    json!(
        days.range(monday.to_owned()..to)
            .collect::<BTreeMap<_, _>>()
    )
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
    for monday in WEEKS {
        let days = within(&days, monday);
        let week = get(Way::Web, &format!("training-week?week={monday}")).await;
        assert_eq!(week["timeZone"], shown);
        let runs = counted(&week["days"], "date", |day| {
            length(&day["cardio"]["activities"])
        });
        assert_eq!(runs, days, "{monday}");
        let counter = |day: &Value| day["privateCounter"]["count"].as_u64().unwrap();
        assert_eq!(counted(&week["days"], "date", counter), days, "{monday}");
        let week = get(Way::App, &format!("training-week?date={monday}")).await;
        assert_eq!(week["timeZone"], shown);
        let runs = counted(&week["days"], "date", |day| length(&day["cardio"]));
        assert_eq!(runs, days, "{monday}");
    }

    let days = json!(days);
    let range = "from=2026-01-12&to=2026-07-05";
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

/// Workouts that began in one second have the same order on the website and in the app.
async fn together(person: &Person<'_>) {
    let number = |id: &Value| id.as_str().unwrap()[24..].parse::<u64>().unwrap();
    for (way, query, cardio, lifting, id) in [
        (
            Way::Web,
            "week",
            "/cardio/activities",
            "/lifting/workouts",
            "id",
        ),
        (Way::App, "date", "/cardio", "/lifting", "workoutId"),
    ] {
        let path = format!("training-week?{query}=2026-05-11");
        let week = body(person.get(way, &path), 200).await;
        let list = |day: &Value, lane: &str| -> Value {
            let lane = day.pointer(lane).unwrap().as_array().unwrap();
            lane.iter().map(|workout| number(&workout[id])).collect()
        };
        let days = week["days"].as_array().unwrap()[..3].iter();
        let days: Value = days
            .map(|day| json!([list(day, cardio), list(day, lifting)]))
            .collect();
        assert_eq!(days, json!([[[2, 1, 3, 4], []], [[5], [6]], [[], [7, 8]]]));
    }
}

/// Of WHOOP cycles that began together, the first id counts everywhere.
async fn one_start(person: &Person<'_>) {
    for (way, path, score) in [
        (Way::App, "health/days?limit=1", "/items/0/recoveryPercent"),
        (Way::App, "health/days/2026-05-12", "/day/recoveryPercent"),
        (
            Way::App,
            "training-week?date=2026-05-11",
            "/days/1/whoop/recoveryPercent",
        ),
        (
            Way::Web,
            "training-week?week=2026-05-11",
            "/days/1/whoop/signal/recoveryScore",
        ),
        (Way::Web, "health/whoop", "/cycles/0/recoveryScore"),
    ] {
        let found = body(person.get(way, path), 200).await;
        assert_eq!(found.pointer(score), Some(&json!(10)), "{path}: {found}");
    }
    // The day is also beside each workout of it.
    for (way, path, score) in [
        (Way::Web, "fitness/summary?tz=UTC", "recoveryScore"),
        (Way::App, "fitness/workouts", "recoveryPercent"),
        (Way::Web, "feed", "recoveryScore"),
        (Way::App, "feed", "recoveryPercent"),
    ] {
        let found = body(person.get(way, path), 200).await;
        let items = found["items"].as_array().unwrap().iter();
        let content = |item: &'_ Value| item.get("content").unwrap_or(item).clone();
        let scores = items.map(|item| content(item)["whoop"][score].clone());
        let scores: Vec<Value> = scores.filter(|score| !score.is_null()).collect();
        assert_eq!(scores, [10, 10], "{path}: {found}");
    }
}

/// The website passes over a zone that it does not know, for the stored one. The app says
/// that it is wrong, on every route.
async fn requested_zone(person: &Person<'_>, reader: &PgPool) {
    let summer = async |zone| within(&days_in(reader, zone).await.0, "2026-06-29");
    let oslo = summer("Europe/Oslo").await;
    let tokyo = summer("Asia/Tokyo").await;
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

/// Usernames that differ only in case match equally well. They still have one order, and
/// the same eight of nine are shown.
async fn same_names(person: &Person<'_>) {
    let web = body(person.get(Way::Web, "social/search?q=samename"), 200).await;
    let app = body(person.get(Way::App, "people?q=samename"), 200).await;
    let expected: Vec<_> = (1..=8).map(|n| format!("twin-{n}")).collect();
    for list in [&web["people"], &app["items"]] {
        let list = list.as_array().unwrap();
        let found: Vec<_> = list.iter().map(|p| &p["user"]["id"]).collect();
        assert_eq!(json!(found), json!(expected));
    }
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

/// The app keeps the city for a zone that PostgreSQL reads wrongly, and does not save a
/// zone that no phone has.
async fn saved_zone(person: &Person<'_>) {
    let save = |zone: &str| person.send(Way::App, Method::PATCH, "me", json!({"timeZone":zone}));
    let no = body(save("Factory"), 422).await;
    assert_eq!(no["error"]["issues"][0]["path"], "timeZone");
    let me = body(person.get(Way::App, "me"), 200).await;
    assert_eq!(me["timeZone"], "europe/oslo");
    for (sent, kept) in [("CET", "Europe/Brussels"), ("US/Eastern", "US/Eastern")] {
        assert_eq!(body(save(sent), 200).await["timeZone"], kept);
        let week = body(person.get(Way::App, "training-week"), 200).await;
        assert_eq!(week["timeZone"], kept);
    }
}

/// A start time that somebody types is the one on their own clock.
async fn typed_time(person: &Person<'_>, reader: &PgPool, stored: &str, shown: &str, same: &str) {
    for date in ["2026-01-20", "2026-07-20"] {
        let id = uuid::Uuid::new_v4();
        let sent = json!({"id":id,"kind":"cardio","sport":"ride","title":"Ride","visibility":"private",
            "date":date,"startTime":"12:00","timeZone":stored,"durationSec":600});
        let request = person.send(Way::Web, Method::POST, "fitness/workouts", sent);
        if shown != stored {
            body(request, 400).await;
            continue;
        }
        body(request, 201).await;
        let right: bool = sqlx::query_scalar(
            "SELECT start_time AT TIME ZONE 'UTC' = ($2::date+time '12:00') AT TIME ZONE $3
               FROM activities WHERE id=$1",
        )
        .bind(id)
        .bind(date.parse::<NaiveDate>().unwrap())
        .bind(same)
        .fetch_one(reader)
        .await
        .unwrap();
        assert!(right, "{date} {stored}");
    }
}

/// An assistant gets the times of tasks and workouts on the clock of the person.
async fn assistant(person: &Person<'_>) {
    let mint = person.send(Way::Web, Method::POST, "muse/token", json!({"label":"Odd"}));
    let mint = body(mint, 201).await;
    let task = json!({"taskId":"0dd30000-0000-4000-8000-000000000002"});
    for (tool, arguments, time) in [
        ("get_task", task, "2026-07-02T00:30:00.000+02:00"),
        // The ride of `typed_time`.
        ("list_workouts", json!({}), "2026-07-20T12:00:00.000+02:00"),
    ] {
        let call = json!({"name":tool,"arguments":arguments});
        let request = person
            .client
            .post(format!("{URL}/mcp"))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(mint["token"].as_str().unwrap())
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":call}));
        let told = request.send().await.unwrap().text().await.unwrap();
        assert!(told.contains(time), "{tool}: {told}");
    }
}

/// A task keeps the city of its due date's zone too, and refuses a zone that no phone has.
async fn due_zone(person: &Person<'_>) {
    let due = |key: &str, zone: &str| json!({"date":"2026-07-02","time":"09:00",(key):zone});
    for (sent, kept) in [
        ("CET", Some("Europe/Brussels")),
        ("wet", Some("Europe/Lisbon")),
        ("US/Eastern", Some("US/Eastern")),
        ("Europe/Oslo", Some("Europe/Oslo")),
        ("Factory", None),
        ("Mars/Base", None),
    ] {
        let status = |good| if kept.is_some() { good } else { 400 };
        let add = json!({"content":"Web","due":due("timezone", sent)});
        let web = person.send(Way::Web, Method::POST, "tasks", add);
        let web = body(web, status(201)).await;
        let edit = json!({"due":due("timezone", sent)});
        let path = "tasks/0dd30000-0000-4000-8000-000000000003";
        let edited = body(
            person.send(Way::Web, Method::PATCH, path, edit),
            status(200),
        )
        .await;
        let status = |good| if kept.is_some() { good } else { 422 };
        let id = uuid::Uuid::new_v4();
        let add = json!({"id":id,"title":"App","due":due("timeZone", sent)});
        let app = person.send(Way::App, Method::POST, "tasks", add);
        let app = body(app, status(201)).await;
        if let Some(kept) = kept {
            for task in [&web["task"], &edited["task"]] {
                assert_eq!(task["due"]["timezone"], kept, "{sent}");
                assert_eq!(task["due"]["time"], "09:00");
            }
            assert_eq!(app["due"]["timeZone"], kept, "{sent}");
            assert_eq!(app["due"]["time"], "09:00");
        } else {
            for no in [web, edited] {
                let why = &no["details"]["fieldErrors"]["due"][0];
                assert_eq!(why, "must be an IANA time zone", "{sent}");
            }
            assert_eq!(app["error"]["issues"][0]["path"], "due", "{sent}");
        }
    }
}

/// A cursor for the year 0 is as wrong as any other that no list gave. A comment with a
/// date that no cursor can name is still shown.
async fn odd_comments(person: &Person<'_>) {
    let workout = "0dd40000-0000-4000-8000-000000000001";
    let book = "book:0dd40000-0000-4000-8000-000000000004:finished";
    let after = |year: &str| {
        let position = json!(["comments", format!("{year}-06-01T12:00:00.000Z"), workout]);
        URL_SAFE_NO_PAD.encode(position.to_string())
    };
    for [app, web] in [
        [
            format!("posts/workout:{workout}/comments"),
            format!("activities/{workout}/comments"),
        ],
        [
            format!("posts/{book}/comments"),
            format!("feed/updates/{book}/comments"),
        ],
    ] {
        for (way, path, list) in [(Way::App, &app, "items"), (Way::Web, &web, "comments")] {
            let page = body(person.get(way, path), 200).await;
            assert_eq!(page[list].as_array().unwrap().len(), 2, "{path}");
            assert_eq!(page[list][0]["body"], "Far");
        }
        let page = |year| person.get(Way::App, &format!("{app}?cursor={}", after(year)));
        assert_eq!(body(page("0001"), 200).await["items"], json!([]));
        let no = body(page("0000"), 422).await;
        assert_eq!(no["error"]["issues"][0]["path"], "cursor");
    }
}
