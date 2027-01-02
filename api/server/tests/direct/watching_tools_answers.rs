//! Every answer of the assistant's tools for films and shows, whole. One person has a full
//! shelf and lives somewhere, and a friend has one film and has not said where. Each asks for the
//! same things and sends the same changes. The accounts are in `watching_answers.sql`.
//!
//! TMDB has no key here, so a search finds only what is stored.
use super::{
    Answers,
    nutrition_tools::{ask, said},
    watching::{fill_of, known, named, rows, start},
};
use crate::{direct_connector_handshake::grant, direct_reads::trap, direct_sharing::Person};
use serde_json::{Value, json};

fn prepare(body: &mut Value) {
    if let Some(Value::Array(content)) = body.pointer_mut("/result/content") {
        let [one] = content.as_mut_slice() else {
            panic!("{content:?}");
        };
        *one = said(one["text"].as_str().unwrap());
        // It is the year where the person lives.
        let year = one.pointer_mut("/data/stats/year");
        if let Some(year) = year.filter(|year| year.as_i64() > Some(2024)) {
            *year = json!("<this year>");
        }
    }
    named(body);
}

type Call = (&'static str, Value);
fn reads() -> Vec<Call> {
    vec![
        ("list_watch_diary", json!({})),
        ("list_watch_diary", json!({"limit":2})),
        (
            "list_watch_diary",
            json!({"kind":"movie","likedOnly":true,"minStars":4}),
        ),
        ("list_watch_diary", json!({"rewatchOnly":true})),
        (
            "list_watch_diary",
            json!({"from":"2024-02-01","to":"2024-03-04"}),
        ),
        (
            "list_watch_diary",
            json!({"from":"2024-03-04","to":"2024-02-01"}),
        ),
        ("list_watch_diary", json!({"from":"2024-02-30"})),
        ("list_watch_diary", json!({"minStars":4.2})),
        ("list_watch_diary", json!({"limit":51})),
        ("list_watch_shelf", json!({})),
        ("list_watch_shelf", json!({"limit":1})),
        ("list_watch_shelf", json!({"kind":"tv","status":"watching"})),
        ("list_watch_shelf", json!({"status":"read"})),
        ("get_watch_entry", json!({"titleId":"TITLE1"})),
        ("get_watch_entry", json!({"entryId":"ENTRY22"})),
        ("get_watch_entry", json!({"entryId":"ENTRY10"})),
        ("get_watch_entry", json!({"titleId":"TITLE8"})),
        (
            "get_watch_entry",
            json!({"titleId":"TITLE1","entryId":"ENTRY1"}),
        ),
        ("get_watch_entry", json!({})),
        ("get_watch_entry", json!({"entryId":"1"})),
        ("get_watch_stats", json!({})),
        ("get_watch_stats", json!({"year":2024})),
        ("get_watch_stats", json!({"year":3001})),
        ("search_watch_titles", json!({"query":" kelp "})),
        (
            "search_watch_titles",
            json!({"query":"elm harbour","kind":"movie","year":2006}),
        ),
        ("search_watch_titles", json!({"query":"nothing like it"})),
        ("search_watch_titles", json!({"query":" "})),
        ("search_watch_titles", json!({"query":"kelp","kind":"book"})),
    ]
}
fn changes() -> Vec<Call> {
    let film = json!({"clientRequestId":"film","titleId":"TITLE1","watchedOn":"2024-05-01","stars":3.5,"liked":true,"review":" Seen again ","tags":[" ice "]});
    let mut other = film.clone();
    other["stars"] = json!(3);
    let episode = |request: &str, number: u8| json!({"clientRequestId":request,"titleId":"TITLE22","episode":{"seasonNumber":1,"episodeNumber":number}});
    vec![
        // One that is new, one that is there, and the same call again.
        (
            "add_to_watchlist",
            json!({"clientRequestId":"add","titleId":"TITLE8"}),
        ),
        (
            "add_to_watchlist",
            json!({"clientRequestId":"add","titleId":"TITLE8"}),
        ),
        (
            "add_to_watchlist",
            json!({"clientRequestId":"add","titleId":"TITLE7"}),
        ),
        (
            "add_to_watchlist",
            json!({"clientRequestId":"there","titleId":"TITLE1"}),
        ),
        (
            "add_to_watchlist",
            json!({"clientRequestId":"show","titleId":"TITLE27"}),
        ),
        (
            "add_to_watchlist",
            json!({"clientRequestId":"none","titleId":"TITLE99"}),
        ),
        (
            "add_to_watchlist",
            json!({"clientRequestId":" ","titleId":"TITLE8"}),
        ),
        // TMDB would have to say more about this one.
        (
            "add_to_watchlist",
            json!({"clientRequestId":"unknown","titleId":"TITLE25"}),
        ),
        ("log_watch", film.clone()),
        ("log_watch", film),
        ("log_watch", other),
        // Today, if the program knows where the person lives.
        (
            "log_watch",
            json!({"clientRequestId":"today","titleId":"TITLE8"}),
        ),
        (
            "log_watch",
            json!({"clientRequestId":"show log","titleId":"TITLE21","watchedOn":null,"stars":null,"rewatch":false}),
        ),
        (
            "log_watch",
            json!({"clientRequestId":"bad","titleId":"TITLE8","watchedOn":"2024-02-30"}),
        ),
        (
            "log_watch",
            json!({"clientRequestId":"bad","titleId":"TITLE8","stars":3.3}),
        ),
        (
            "log_watch",
            json!({"clientRequestId":"bad","titleId":"TITLE8","tags":[" "]}),
        ),
        (
            "rate_title",
            json!({"clientRequestId":"rate","titleId":"TITLE2","stars":5}),
        ),
        (
            "rate_title",
            json!({"clientRequestId":"rate","titleId":"TITLE3","stars":5}),
        ),
        (
            "rate_title",
            json!({"clientRequestId":"clear","titleId":"TITLE1","stars":null,"liked":false}),
        ),
        (
            "rate_title",
            json!({"clientRequestId":"nothing","titleId":"TITLE1"}),
        ),
        (
            "rate_title",
            json!({"clientRequestId":"new","titleId":"TITLE5","liked":true}),
        ),
        (
            "update_watch_log",
            json!({"clientRequestId":"edit","logId":"LOG1","stars":1,"review":null,"tags":["x"],"watchedOn":null}),
        ),
        (
            "update_watch_log",
            json!({"clientRequestId":"edit","logId":"LOG1","stars":1,"review":null,"tags":["x"],"watchedOn":null}),
        ),
        (
            "update_watch_log",
            json!({"clientRequestId":"edit none","logId":"LOG1"}),
        ),
        (
            "update_watch_log",
            json!({"clientRequestId":"edit gone","logId":"LOG99","stars":1}),
        ),
        (
            "delete_watch_log",
            json!({"clientRequestId":"delete","logId":"LOG2"}),
        ),
        (
            "delete_watch_log",
            json!({"clientRequestId":"delete","logId":"LOG2"}),
        ),
        (
            "delete_watch_log",
            json!({"clientRequestId":"delete again","logId":"LOG2"}),
        ),
        // One that was watched already, a new one, one that has not aired, and one too many.
        ("mark_episodes_watched", episode("one", 1)),
        ("mark_episodes_watched", episode("two", 2)),
        ("mark_episodes_watched", episode("two", 2)),
        ("mark_episodes_watched", episode("four", 4)),
        ("mark_episodes_watched", episode("nine", 9)),
        (
            "mark_episodes_watched",
            json!({"clientRequestId":"up to","titleId":"TITLE22","upTo":{"seasonNumber":1,"episodeNumber":3},"watchedOn":"2024-05-02"}),
        ),
        (
            "mark_episodes_watched",
            json!({"clientRequestId":"back","titleId":"TITLE22","seasonNumber":1,"unmark":true,"watchedOn":null}),
        ),
        (
            "mark_episodes_watched",
            json!({"clientRequestId":"end","titleId":"TITLE27","seasonNumber":1,"watchedOn":"2024-05-03"}),
        ),
        (
            "mark_episodes_watched",
            json!({"clientRequestId":"both","titleId":"TITLE22","seasonNumber":1,"episode":{"seasonNumber":1,"episodeNumber":1}}),
        ),
        (
            "mark_episodes_watched",
            json!({"clientRequestId":"a film","titleId":"TITLE1","seasonNumber":1,"watchedOn":null}),
        ),
        (
            "mark_episodes_watched",
            json!({"clientRequestId":"not here","titleId":"TITLE24","seasonNumber":1,"watchedOn":null}),
        ),
        (
            "remove_from_shelf",
            json!({"clientRequestId":"remove","entryId":"ENTRY5"}),
        ),
        (
            "remove_from_shelf",
            json!({"clientRequestId":"remove","entryId":"ENTRY5"}),
        ),
        (
            "remove_from_shelf",
            json!({"clientRequestId":"remove again","entryId":"ENTRY5"}),
        ),
    ]
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let (proxy, asked) = trap().await;
    let (setup, newest) = start(&proxy).await;
    let client = &setup.client;
    let owner = Person::sign_in(client, &setup.auth, "watch-asks", 1).await;
    let friend = Person::sign_in(client, &setup.auth, "watch-other", 2).await;
    let mut answers = Answers::new(client, &[], newest.and_utc(), known(), prepare);
    let mut bearers = vec![];
    for person in [&owner, &friend] {
        bearers.push((person.id, grant(person, "read write").await));
    }
    let after = [
        ("list_watch_diary", json!({})),
        ("list_watch_shelf", json!({})),
    ];
    for (tool, sent) in reads().into_iter().chain(changes()).chain(after) {
        // The ids are those of the first one, also when the friend asks.
        let sent = serde_json::from_str(&fill_of(6, &sent.to_string())).unwrap();
        for (who, bearer) in &bearers {
            let request = ask(client, bearer, tool, &sent);
            answers.add(format!("{who} {tool} {sent}"), request).await;
        }
    }
    // With a token that only reads, the tools that change something are not there.
    let reader = grant(&owner, "read").await;
    for (tool, sent) in [
        ("list_watch_shelf", json!({"limit":1})),
        (
            "add_to_watchlist",
            json!({"clientRequestId":"reader","titleId":fill_of(6, "TITLE7")}),
        ),
    ] {
        let name = format!("{} with a token that reads {tool} {sent}", owner.id);
        answers.add(name, ask(client, &reader, tool, &sent)).await;
    }
    let nobody = ask(client, "unknown", "list_watch_shelf", &json!({}));
    answers.add("nobody list_watch_shelf".into(), nobody).await;
    rows(&mut answers, &setup, &[&owner, &friend]).await;
    answers.outside(&asked);
    answers.compare(
        "watching_tools",
        include_str!("watching_tools_answers.json"),
    );
}
