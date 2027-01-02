//! Every answer of the task tools, whole, as an assistant gets them: for an account with
//! tasks, a friend of it, one with a comment from Todoist, and two without a time zone.
use super::{
    Answers, Setup, URL,
    productivity::{self, Day},
};
use crate::{
    direct_connector_handshake::grant,
    direct_sharing::{Person, Way, body},
};
use chrono::{DateTime, Utc};
use regex::{Captures, Regex};
use serde_json::{Value, json};
use std::sync::LazyLock;

const FIXTURE: &str = include_str!("task_tools_answers.sql");

/// What each tool is asked for. The words in capitals are explained at `Day::fill`.
fn calls() -> Vec<(&'static str, Value)> {
    let list = |sent| ("list_tasks", sent);
    let add = |sent| ("add_task", sent);
    let update = |sent| ("update_task", sent);
    let done = |sent| ("complete_task", sent);
    vec![
        ("list_task_projects", json!({})),
        ("list_task_projects", json!({"includeArchived":true})),
        list(json!({"view":"today"})),
        list(json!({"view":"upcoming"})),
        list(json!({"view":"upcoming","days":60,"limit":2})),
        list(json!({"view":"inbox"})),
        list(json!({"view":"project","projectId":"PROJECT202"})),
        list(json!({"view":"project","projectId":"PROJECT202","completed":true})),
        list(json!({"view":"project"})),
        list(json!({"view":"label","label":"quick"})),
        list(json!({"view":"filter","filterId":"FILTER201"})),
        list(json!({"view":"filter","filterId":"FILTER202"})),
        list(json!({"view":"everything"})),
        ("search_tasks", json!({"query":"plumber"})),
        ("search_tasks", json!({"query":"x"})),
        ("get_task", json!({"taskId":"TASK201"})),
        ("get_task", json!({"taskId":"TASK221"})),
        (
            "get_task",
            json!({"taskId":"TASK221","includeComments":false}),
        ),
        ("get_task", json!({"taskId":"TASK231"})),
        add(json!({"clientRequestId":"one","text":"Call Ann tomorrow 6pm @quick p2"})),
        add(json!({"clientRequestId":"one","text":"Call Ann tomorrow 6pm @quick p2"})),
        add(json!({"clientRequestId":"two","text":"Stretch every day at 7am"})),
        add(json!({"clientRequestId":"three","text":"Ann tomorrow","due":null,"priority":"p4"})),
        add(
            json!({"clientRequestId":"four","content":"Ann tomorrow","description":"As written",
            "projectId":"PROJECT202","sectionId":"SECTION201","labels":["new"],"priority":"p1",
            "due":{"date":"TODAY+2","time":"08:00"},"deadline":"TODAY+9","duration":{"amount":2,"unit":"day"}}),
        ),
        add(
            json!({"clientRequestId":"five","content":"Below","parentTaskId":"TASK201","projectId":"PROJECT202"}),
        ),
        add(json!({"clientRequestId":"six","content":"Both","text":"Both"})),
        add(json!({"clientRequestId":"seven","content":" "})),
        add(json!({"content":"Without an id"})),
        update(
            json!({"taskId":"TASK205","version":1,"content":"Plant the tulips","priority":"p1","labels":["deep"],
            "due":{"repeat":"every week","date":"2090-03-04"},"deadline":"2090-03-05"}),
        ),
        update(json!({"taskId":"TASK205","version":1,"content":"From before"})),
        update(json!({"taskId":"TASK205","due":null,"deadline":null,"projectId":"PROJECT201"})),
        update(json!({"taskId":"TASK205"})),
        update(json!({"taskId":"TASK211","content":"Somebody's"})),
        done(json!({"taskId":"TASK204","version":1})),
        done(json!({"taskId":"TASK204","version":1})),
        done(json!({"taskId":"TASK204","version":2,"forever":true})),
        done(json!({"taskId":"TASK201","version":1})),
        // Nobody wrote a text for its due date.
        done(json!({"taskId":"TASK208","version":1})),
        done(json!({"taskId":"TASK231","version":1})),
        done(json!({"taskId":"TASK231","version":1,"today":"2090-01-05"})),
        ("reopen_task", json!({"taskId":"TASK201"})),
        ("reopen_task", json!({"taskId":"TASK211"})),
        ("reopen_task", json!({"taskId":"TASK204","version":1})),
    ]
}

/// A tool answers with a line for people, and with its data as JSON in a block that is
/// marked with a number of its own.
fn prepare(body: &mut Value) {
    static OWN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"content [0-9a-f]{12}|UTC day, \d{4}-\d\d-\d\d").unwrap());
    let Some(content) = body.pointer_mut("/result/content/0/text") else {
        return productivity::prepare(body);
    };
    let lines = content.as_str().unwrap().lines();
    let lines: Value = lines
        .map(|line| match serde_json::from_str::<Value>(line) {
            Ok(mut data) if data.is_object() => {
                productivity::prepare(&mut data);
                data
            }
            _ => json!(OWN.replace_all(line, |found: &Captures| {
                let day = found[0].starts_with("UTC");
                if day {
                    "UTC day, <today>"
                } else {
                    "content <number>"
                }
            })),
        })
        .collect();
    *content = lines;
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let setup = Setup::new().await;
    let client = &setup.client;
    let full = Person::sign_in(client, &setup.auth, "tools-full", 1).await;
    let other = Person::sign_in(client, &setup.auth, "tools-other", 2).await;
    let linked = Person::sign_in(client, &setup.auth, "tools-linked", 3).await;
    let nowhere = Person::sign_in(client, &setup.auth, "tools-nowhere", 4).await;
    let day = Day::of(&full).await;
    let task = body(full.get(Way::App, &day.fill(0, "tasks/TASK201")), 200).await;
    let newest = task["task"]["createdAt"].as_str().unwrap();
    let newest: DateTime<Utc> = newest.parse().unwrap();
    let mut answers = Answers::new(client, &[], newest, FIXTURE, prepare);

    let mut bearers = vec![];
    for person in [&full, &other, &linked, &nowhere] {
        bearers.push((person.id, grant(person, "read write").await));
    }
    // With a token that only reads, the tools that change something are not there.
    let reader = grant(&full, "read").await;
    let call = |bearer: &str, tool: &str, sent: &Value| {
        let sent: Value = serde_json::from_str(&day.fill(0, &sent.to_string())).unwrap();
        let sent = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":tool,"arguments":sent}});
        let request = client.post(format!("{URL}/mcp"));
        request
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(bearer)
            .json(&sent)
    };
    for (tool, sent) in calls() {
        for (person, bearer) in &bearers {
            let name = format!("{person} {tool} {sent}");
            answers.add(name, call(bearer, tool, &sent)).await;
        }
    }
    for (tool, sent) in [
        ("list_tasks", json!({"view":"inbox"})),
        (
            "add_task",
            json!({"content":"Not allowed","clientRequestId":"reader"}),
        ),
        ("complete_task", json!({"taskId":"TASK206","version":1})),
    ] {
        let name = format!("tools-full with a token that reads {tool} {sent}");
        answers.add(name, call(&reader, tool, &sent)).await;
    }
    // Both repeat, and nobody knows the rule of the first one. That of the other is in Todoist.
    let repeat = Person::sign_in(client, &setup.auth, "tools-repeat", 5).await;
    let bearer = grant(&repeat, "read write").await;
    for (tool, sent) in [
        (
            "complete_task",
            json!({"taskId":"TASK241","version":1,"today":"2090-01-02"}),
        ),
        (
            "complete_task",
            json!({"taskId":"TASK242","version":1,"today":"2090-01-02"}),
        ),
        ("list_tasks", json!({"view":"inbox"})),
        (
            "complete_task",
            json!({"taskId":"TASK241","version":1,"forever":true}),
        ),
    ] {
        let name = format!("tools-repeat {tool} {sent}");
        answers.add(name, call(&bearer, tool, &sent)).await;
    }
    answers.compare("task_tools", include_str!("task_tools_answers.json"));
}
