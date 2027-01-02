use super::{
    check, database,
    direct_busy::{call_again, come_back, hold, reads, tool, turns},
    direct_busy_media::keyed,
    direct_connector_handshake::grant,
    direct_sharing::{Person, Way, body},
};
use chrono::{Datelike, Days};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// What the changes below write to. Reading these tables still works.
const TABLES: [&str; 3] = ["bowel_movements", "user_preferences", "weather_locations"];
const GOALS: &str = "weekly-goals?timeZone=UTC";

/// The dashboard's week, its goals and counter, and the weather while the database is
/// busy.
pub async fn run(person: &Person<'_>, friend: &Person<'_>) {
    let keys: [Uuid; 3] = std::array::from_fn(|_| Uuid::new_v4());
    let today = chrono::Utc::now().date_naive();
    let monday = today - Days::new(today.weekday().num_days_from_monday().into());
    let web = |method: Method, path: &str, sent: Value| person.send(Way::Web, method, path, sent);
    let goal = |sent: Value| web(Method::PATCH, GOALS, sent);
    let place = |name: &str| json!({"name":name,"latitude":60.4,"longitude":5.3});
    // What each is, when it works, and how it is sent. Both places are removed first.
    let changes = || -> [(u16, RequestBuilder); 10] {
        [
            (200, web(Method::DELETE, "settings/weather", Value::Null)),
            (
                204,
                keyed(
                    person,
                    keys[0],
                    Method::DELETE,
                    "settings/weather/place",
                    Value::Null,
                ),
            ),
            (200, goal(json!({"goal":"food","target":6}))),
            (200, goal(json!({"goal":"workouts","target":4}))),
            (
                204,
                web(
                    Method::POST,
                    "training-week",
                    json!({"action":"log","requestId":keys[1]}),
                ),
            ),
            (
                200,
                web(
                    Method::PUT,
                    "settings/weather",
                    json!({"place":place("Oslo"),"timeZone":"UTC"}),
                ),
            ),
            (
                200,
                keyed(
                    person,
                    keys[2],
                    Method::PUT,
                    "settings/weather/place?timeZone=UTC",
                    place("Bergen"),
                ),
            ),
            (200, goal(json!({"week":monday,"paused":true}))),
            (200, goal(json!({"goal":"tasks","target":12}))),
            (
                200,
                web(
                    Method::PUT,
                    "settings/weather",
                    json!({"temperatureUnit":"f"}),
                ),
            ),
        ]
    };
    let auth = PgPool::connect(&database("auth", "AUTH_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let writer = PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let seen = turns(friend, &auth, &writer, &TABLES, changes).await;
    writer.close().await;
    let more = ["bowel_movements", "weather_locations"].map(|table| seen.more(person.id, table));
    assert_eq!(more, [1, 1]);
    let weather = body(person.get(Way::Web, "settings/weather"), 200).await;
    assert_eq!(weather["location"]["name"], "Bergen");
    assert_eq!(weather["temperatureUnit"], "f");
    let goals = body(person.get(Way::Web, GOALS), 200).await["goals"].take();
    let targets = ["food", "workouts", "tasks"].map(|name| goals[name]["target"].clone());
    assert_eq!(json!(targets), json!([6, 4, 12]));

    let bearer = grant(person, "read write").await;
    let days = format!("weather?start={today}&end={today}");
    let analytics = ["nutrition", "recovery", "reading", "watching", "tasks"]
        .map(|area| format!("analytics/areas?area={area}&from=2026-05-01&to=2026-05-10&tz=UTC"));
    let workouts = ["overview", "timeseries", "tops"]
        .map(|view| format!("analytics/fitness/{view}?from=2026-05-01&to=2026-05-10&tz=UTC"));
    let mut paths = vec![
        (Way::Web, "streak"),
        (Way::Web, "training-week?timeZone=UTC"),
        (Way::Web, GOALS),
        (Way::Web, "fitness/summary"),
        (Way::Web, "dashboard/media"),
        (Way::Web, "health/whoop"),
        (Way::Web, "settings/weather"),
        (Way::Web, days.as_str()),
        (Way::App, "home?timeZone=UTC"),
        (Way::App, "home/media"),
        (Way::App, "training-week?timeZone=UTC"),
    ];
    paths.extend(
        analytics
            .iter()
            .chain(&workouts)
            .map(|p| (Way::Web, p.as_str())),
    );
    let tables = [
        "activities",
        "bowel_movements",
        "integration_accounts",
        "nutrition_log_entries",
        "reading_entries",
        "streak_days",
        "task_completions",
        "user_preferences",
        "watch_logs",
        "weather_locations",
        "whoop_cycles",
    ];
    reads(person, &auth, &tables, &paths).await;
    one_shelf(person, &auth).await;
    counter(person, &auth, &bearer).await;
    phone(person, &auth).await;
    answer_lost(person, &auth).await;
    auth.close().await;
}

/// When only the films and shows cannot be read, the books are there all the same. And the other
/// way round.
async fn one_shelf(person: &Person<'_>, auth: &PgPool) {
    let media = async || {
        let (web, app) = tokio::join!(
            body(person.get(Way::Web, "dashboard/media"), 200),
            body(person.get(Way::App, "home/media"), 200),
        );
        [web, app]
    };
    let film = json!({"titleId":"20170000-0000-4000-b000-000000000003","watchedOn":"2026-03-01"});
    body(
        person.send(Way::Web, Method::POST, "watching/logs", film),
        201,
    )
    .await;
    let all = media().await;
    for (table, hidden, shown) in [
        ("watch_logs", "watching", "books"),
        ("reading_entries", "books", "watching"),
    ] {
        let held = hold(auth, &[table]).await;
        let some = media().await;
        held.rollback().await.unwrap();
        for (all, some) in all.iter().zip(some) {
            assert!(!all[hidden].is_null() && !all[shown].is_null(), "{all}");
            assert!(some[hidden].is_null(), "{some}");
            assert_eq!(some[shown], all[shown]);
        }
    }
}

async fn owned(person: &Person<'_>, auth: &PgPool) -> Value {
    sqlx::query_scalar("SELECT sharing_test.owned($1)")
        .bind(person.id)
        .fetch_one(auth)
        .await
        .unwrap()
}

/// The assistant's tools for the same counter.
async fn counter(person: &Person<'_>, auth: &PgPool, bearer: &str) {
    let count = async || {
        owned(person, auth).await["bowel_movements"]
            .as_array()
            .unwrap()
            .len()
    };
    let log = || {
        let sent = json!({"note":"Busy","clientRequestId":"busy counter"});
        tool(person, bearer, "log_bowel_movement", sent)
    };
    let before = count().await;
    let held = hold(auth, &["bowel_movements"]).await;
    let (logged, listed) = tokio::join!(
        log(),
        tool(person, bearer, "list_bowel_movements", json!({})),
    );
    held.rollback().await.unwrap();
    for reply in [logged, listed] {
        call_again(&reply);
    }
    assert_eq!(count().await, before);
    for _ in 0..2 {
        let reply = log().await;
        assert!(reply["isError"] != true, "{reply}");
        assert_eq!(count().await, before + 1);
    }
}

/// What the phone sends. The same batch can come again, and then it changes nothing.
async fn phone(person: &Person<'_>, auth: &PgPool) {
    let app = |method: Method, path: &str, sent: Value| person.send(Way::App, method, path, sent);
    let connect = || app(Method::PUT, "apple-health", Value::Null);
    let disconnect = || app(Method::DELETE, "apple-health", Value::Null);
    let unlink = || {
        let path = "integrations/apple-health";
        person.send(Way::Web, Method::DELETE, path, Value::Null)
    };
    let connected = body(connect(), 200).await;
    let sent = json!({"connectionId":connected["connectionId"],"deleted":[],
        "sources":[{"name":"Phone","bundleId":"test"}],
        "samples":[{"uuid":Uuid::new_v4(),"kind":"quantity","type":"Steps","source":0,
            "unit":"count","value":12,"start":"2026-03-04T08:00:00Z"}]});
    let batch = || app(Method::POST, "apple-health/batches", sent.clone());

    let held = hold(auth, &["apple_health_connections"]).await;
    let waiting = [
        connect(),
        batch(),
        disconnect(),
        unlink(),
        person.get(Way::App, "apple-health"),
        person.get(Way::Web, "integrations/apple-health"),
    ];
    let waiting = waiting.map(|request| tokio::spawn(async { request.send().await.unwrap() }));
    for reply in waiting {
        come_back(reply.await.unwrap()).await;
    }
    held.rollback().await.unwrap();

    assert_eq!(body(connect(), 200).await, connected, "nothing was saved");
    for (added, unchanged) in [(1, 0), (0, 1)] {
        let counts = body(batch(), 200).await;
        assert_eq!(counts["added"], added, "{counts}");
        assert_eq!(counts["unchanged"], unchanged, "{counts}");
    }
    for (request, status) in [(disconnect(), 204), (disconnect(), 204), (unlink(), 200)] {
        check(request, status).await;
    }
}

/// The goal is saved when only the weeks cannot be read. The same change again sets the
/// same goal.
async fn answer_lost(person: &Person<'_>, auth: &PgPool) {
    let change = || {
        let sent = json!({"goal":"food","target":3});
        person.send(Way::Web, Method::PATCH, GOALS, sent)
    };
    let saved = async || {
        owned(person, auth).await["user_preferences"][0]["preferences"]["weeklyGoals"].take()
    };
    let held = hold(auth, &["nutrition_log_entries"]).await;
    let reply = change().send().await.unwrap();
    held.rollback().await.unwrap();
    come_back(reply).await;
    let first = saved().await;
    let targets = first["food"]["targets"].as_array().unwrap();
    assert_eq!(targets.last().unwrap()["target"], 3);
    let reply = body(change(), 200).await;
    assert_eq!(reply["goals"]["food"]["target"], 3);
    assert_eq!(saved().await, first);
}
