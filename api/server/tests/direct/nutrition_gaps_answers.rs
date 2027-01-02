//! What a day and a week show when a stored amount is no number: that amount counts as nothing
//! and is not set, and everything else is there. On the website, in the app and for an
//! assistant. The fixture has more about the rows.
use super::{Answers, Setup, URL};
use crate::{
    check,
    direct_sharing::{Person, Way},
};
use chrono::{DateTime, Utc};
use reqwest::Method;
use serde_json::{Value, json};

/// The day it is now stands in every week.
fn prepare(body: &mut Value) {
    if let Some(today) = body.get_mut("today") {
        *today = json!("<today>");
    }
    // What a tool says is a text with the data in it, between two marks of its own.
    if let Some(text) = body.pointer_mut("/result/content/0/text") {
        let data = text.as_str().unwrap().split_once("\nData:\n").unwrap().1;
        let data: Vec<_> = data.lines().collect();
        *text = serde_json::from_str(data[1]).unwrap();
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let setup = Setup::new().await;
    let owner = Person::sign_in(&setup.client, &setup.auth, "gaps-owner", 1).await;
    let mut answers = Answers::new(
        &setup.client,
        &[],
        DateTime::<Utc>::MIN_UTC,
        include_str!("nutrition_gaps_answers.sql"),
        prepare,
    );
    for (way, path) in [
        (Way::Web, "nutrition/day?date=2021-05-10"),
        (Way::Web, "nutrition/day?date=2021-05-11"),
        (Way::App, "nutrition/days/2021-05-10"),
        (Way::App, "nutrition/days/2021-05-11"),
        (Way::Web, "training-week?week=2021-05-10"),
        (Way::App, "training-week?date=2021-05-10"),
    ] {
        let client = match way {
            Way::Web => "website",
            Way::App => "app",
        };
        answers
            .add(format!("{client} {path}"), owner.get(way, path))
            .await;
    }
    let made = json!({"label":"Test assistant"});
    let made = owner.send(Way::Web, Method::POST, "muse/token", made);
    let made: Value = check(made, 201).await.json().await.unwrap();
    for day in ["2021-05-10", "2021-05-11"] {
        let asked = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"get_nutrition_day","arguments":{"localDate":day}}});
        let request = setup
            .client
            .post(format!("{URL}/mcp"))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(made["token"].as_str().unwrap())
            .json(&asked);
        answers
            .add(format!("assistant get_nutrition_day {day}"), request)
            .await;
    }
    answers.compare(
        "nutrition_gaps",
        include_str!("nutrition_gaps_answers.json"),
    );
}
