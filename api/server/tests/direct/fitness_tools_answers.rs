//! Every answer of the four tools about workouts, whole, as an assistant gets them. The
//! accounts are those of `fitness_answers.sql`. What Strava sent is never in an answer.
use super::{
    Answers, Setup, URL,
    fitness::{BEGAN, IDS, name_days, prepare},
};
use crate::{
    direct_connector_handshake::grant,
    direct_sharing::{Person, Way, body},
};
use chrono::{DateTime, NaiveDate, SecondsFormat, TimeDelta, Utc};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

fn workout(number: u32) -> String {
    format!("a7a10000-0000-4000-8000-{number:012}")
}

/// What each tool is asked for, by everybody.
fn calls() -> Vec<(&'static str, Value)> {
    let list = |sent| ("list_workouts", sent);
    let get = |id: &str| ("get_workout", json!({"workoutId":id}));
    let sum = |sent| ("fitness_summary", sent);
    let log = |sent| ("log_activity", sent);
    let swim = json!({"clientRequestId":"one","sport":"other","title":" Swim ","startTime":"2026-03-10T07:00","durationSec":1805,
        "distanceM":1500,"elevationGainM":0,"caloriesKcal":300,"avgHr":120,"maxHr":150,"rpe":4,"notes":"Cold"});
    let mut other = swim.clone();
    other["title"] = json!("Dive");
    let mut offset = swim.clone();
    offset["clientRequestId"] = json!("two");
    offset["startTime"] = json!("2026-03-10T07:00:00.5+01:00");
    offset["endTime"] = json!("2026-03-10T07:30:05+01:00");
    offset["visibility"] = json!("friends");
    vec![
        list(json!({})),
        list(json!({"limit":2})),
        list(json!({"sport":"strength","limit":3})),
        // A day is one of the account, and a time without an offset is there too.
        list(json!({"from":"2026-02-09","to":"2026-02-09"})),
        list(json!({"from":"2026-02-09T23:30:00Z","to":"2026-02-10T04:30:00Z"})),
        list(json!({"from":"2026-02-09T18:30","to":"2026-02-09T23:30"})),
        list(json!({"from":"2026-02-10","to":"2026-02-09"})),
        list(json!({"from":"2026-03-08T02:30"})),
        list(json!({"from":"2026-02-30"})),
        list(json!({"from":"soon"})),
        list(json!({"sport":"chess"})),
        list(json!({"limit":0})),
        get(&workout(1)),
        get(&workout(2)),
        get(&workout(4)),
        get(&workout(5)),
        get(&workout(10)),
        get(&workout(12)),
        get(&workout(101)),
        get(&workout(301)),
        get("one"),
        sum(json!({"from":"2026-02-01","to":"2026-03-31"})),
        sum(json!({"to":"2026-02-28"})),
        sum(json!({"from":"2026-02-02T15:00:00Z","to":"2026-02-02T16:00:00Z"})),
        sum(json!({"from":"2026-02-10","to":"2026-02-09"})),
        sum(json!({"from":"2026-02-30"})),
        log(swim.clone()),
        log(swim),
        log(other),
        log(offset),
        log(json!({"clientRequestId":"three","sport":"walk","startTime":"2026-03-08T02:30"})),
        log(json!({"clientRequestId":"four","sport":"walk","startTime":"yesterday"})),
        log(json!({"clientRequestId":"five","sport":"chess"})),
        log(json!({"sport":"walk"})),
        log(
            json!({"clientRequestId":"six","sport":"run","startTime":"2026-03-11T06:00:00Z","distanceM":-1}),
        ),
        // It begins now, and has only what it needs.
        log(json!({"clientRequestId":"seven","sport":"run"})),
        list(json!({"from":"2026-03-09","limit":5})),
        sum(json!({"from":"2026-03-09","to":"2026-03-12"})),
    ]
}

/// A tool answers with a line for people, and with data between two marks that have a number
/// of their own.
fn opened(body: &mut Value) {
    static DATA: LazyLock<Regex> = LazyLock::new(|| {
        let mark = "content ([0-9a-f]{12})⟧";
        Regex::new(&format!(
            "^([^\n]*)\nData:\n⟦{mark}\n([^\n⟦⟧〚〛]*)\n⟦/{mark}$"
        ))
        .unwrap()
    });
    if let Some(text) = body.pointer_mut("/result/content/0/text") {
        let whole = text.as_str().unwrap().to_owned();
        if let Some(found) = DATA.captures(&whole)
            && found[2] == found[4]
        {
            let data: Value = serde_json::from_str(&found[3]).unwrap();
            *text = json!({"told":found[1],"data":data});
        }
    }
    prepare(body);
}

/// A time at the end of an hour or of 30 days before now gets a name.
fn name_now(value: &mut Value) {
    match value {
        Value::String(text) => {
            let Ok(at) = DateTime::parse_from_rfc3339(text) else {
                return;
            };
            let (at, began) = (at.to_utc(), *BEGAN.get().unwrap());
            let before = TimeDelta::days(30);
            if at >= began - before && at <= Utc::now() - before {
                *text = "<now -30 days>".into();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(name_now),
        Value::Object(fields) => fields.values_mut().for_each(name_now),
        _ => {}
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    BEGAN.set(Utc::now()).unwrap();
    let setup = Setup::new().await;
    let client = &setup.client;
    let long_ago = "1900-01-01T00:00:00Z".parse().unwrap();
    let mut answers = Answers::new(client, &[], long_ago, &IDS, opened);
    let mut people = vec![];
    for id in [
        "fit-full",
        "fit-friend",
        "fit-empty",
        "fit-ended",
        "fit-today",
    ] {
        let person = Person::sign_in(client, &setup.auth, id, 1).await;
        let bearer = grant(&person, "read write").await;
        people.push((person, bearer));
    }
    let call = |bearer: &str, tool: &str, sent: &Value| {
        let sent = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":tool,"arguments":sent}});
        client
            .post(format!("{URL}/mcp"))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(bearer)
            .json(&sent)
    };
    for (tool, sent) in calls() {
        for (person, bearer) in &people[..4] {
            let name = format!("{} {tool} {sent}", person.id);
            answers.add(name, call(bearer, tool, &sent)).await;
        }
    }
    let reader = grant(&people[0].0, "read").await;
    for (tool, sent) in [
        ("get_workout", json!({"workoutId":workout(101)})),
        (
            "log_activity",
            json!({"clientRequestId":"reader","sport":"run"}),
        ),
    ] {
        let name = format!("fit-full with a token that reads {tool} {sent}");
        answers.add(name, call(&reader, tool, &sent)).await;
    }
    // What one call saved is in the app too, as the same workout.
    let logged = body(people[0].0.get(Way::App, "fitness/workouts?q=Swim"), 200).await;
    assert_eq!(logged["items"].as_array().unwrap().len(), 2, "{logged}");

    // Without dates the summary has the last 30 days until now, or until the end of a day.
    let (today, bearer) = people.last().unwrap();
    let week = body(today.get(Way::Web, "training-week"), 200).await;
    let day: NaiveDate = week["today"].as_str().unwrap().parse().unwrap();
    let first = answers.found.len();
    let soon = (Utc::now() + TimeDelta::hours(1)).to_rfc3339_opts(SecondsFormat::Millis, true);
    for (told, sent) in [
        ("{}", json!({})),
        ("until today", json!({"to":day})),
        ("from today", json!({"from":day})),
        ("from in an hour", json!({"from":soon})),
    ] {
        let name = format!("fit-today fitness_summary {told}");
        answers
            .add(name, call(bearer, "fitness_summary", &sent))
            .await;
    }
    let sent = json!({"from":day - TimeDelta::days(29)});
    let name = "fit-today list_workouts of 30 days".to_owned();
    answers
        .add(name, call(bearer, "list_workouts", &sent))
        .await;
    for answer in &mut answers.found[first..] {
        name_now(answer);
        name_days(answer, day, "today", week["timeZone"].as_str().unwrap());
    }

    for answer in &answers.found {
        let request = answer["request"].as_str().unwrap();
        let body = answer["body"].to_string();
        assert!(
            !body.contains("Strava") && !body.contains("trava_route"),
            "{request}: {body}"
        );
        assert!(
            request.starts_with("fit-full") || !body.contains("Full"),
            "{request}: {body}"
        );
    }
    answers.compare("fitness_tools", include_str!("fitness_tools_answers.json"));
}
