//! Every answer about activity on GitHub, whole, for an account with activity, one that
//! is still being read, one whose connection ended, one without any, and one with two
//! repositories of one name. The routes that connect are the same for every service. They
//! are tested in `connections`.
use super::{
    Answers, Setup,
    productivity::{self, Day, Step, note, send},
};
use crate::direct_sharing::{Person, Way, body};
use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, Utc};
use reqwest::Method;
use serde_json::{Value, json};

const FIXTURE: &str = include_str!("github_answers.sql");
const READS: [(Way, &str); 5] = [
    (Way::Web, "integrations/github/activity"),
    (Way::Web, "integrations/github/available"),
    (Way::Web, "integrations/github/sharing"),
    (Way::Web, "integrations/github/setup"),
    (Way::App, "github/activity"),
];
const KINDS: [&str; 7] = [
    "commits",
    "prsOpened",
    "prsMerged",
    "prsClosed",
    "reviews",
    "comments",
    "issuesOpened",
];

fn steps() -> Vec<Step> {
    let share = |sent| {
        let path = "integrations/github/sharing";
        (Way::Web, Method::POST, path, None, sent)
    };
    vec![
        share(json!({})),
        share(json!({"enabled":"no"})),
        share(json!({"enabled":false})),
        share(json!({"enabled":true})),
        share(json!({"shareTotals":false})),
    ]
}

/// The counts of a row, in the order of `KINDS`.
fn counts(row: &Value) -> [i64; 7] {
    KINDS.map(|kind| row[kind].as_i64().unwrap())
}
fn sum<'a>(rows: impl Iterator<Item = &'a Value>) -> [i64; 7] {
    rows.map(counts).fold([0; 7], |mut all, row| {
        all.iter_mut().zip(row).for_each(|(all, n)| *all += n);
        all
    })
}

/// A month or a year can start between two days of the fixture, and then its sums are
/// others. So these are checked here against the days, and only the rest is stored.
fn prepare(body: &mut Value) {
    let app = body.get("activity").is_some_and(Value::is_object);
    let summary = if app {
        &mut body["activity"]
    } else {
        &mut *body
    };
    if summary["days"].is_array() {
        let field = if app { "date" } else { "day" };
        let date = |row: &Value, field: &str| row[field].as_str().unwrap().parse::<NaiveDate>();
        let today = date(summary, "today").unwrap();
        let monday = date(summary, "weekStart").unwrap();
        let days = summary["days"].as_array().unwrap().clone();
        let since = |fits: &dyn Fn(NaiveDate) -> bool| {
            sum(days.iter().filter(|row| {
                let day = date(row, field).unwrap();
                day <= today && fits(day)
            }))
        };
        let totals = &mut summary["totals"];
        let month = since(&|day| (day.year(), day.month()) == (today.year(), today.month()));
        assert_eq!(counts(&totals["month"]), month, "month of {today}");
        let year = since(&|day| day.year() == today.year());
        assert_eq!(counts(&totals["year"]), year, "year of {today}");
        *totals = json!({"week":totals["week"]});

        // The day before the oldest of the days is only in the sum of its year.
        let (recent, old): (Vec<_>, Vec<_>) = summary["years"]
            .as_array()
            .unwrap()
            .iter()
            .cloned()
            .partition(|row| row["year"].as_i64().unwrap() > 2020);
        let mut expected = sum(days.iter());
        expected[5] += if days.len() > 1 { 64 } else { 0 };
        assert_eq!(sum(recent.iter()), expected, "years until {today}");
        let years = recent.iter().map(|row| row["year"].as_i64().unwrap());
        assert!(years.is_sorted_by(|a, b| a > b));
        summary["years"] = json!(old);

        // On a Monday two of the days are one. The issues are those of the Monday.
        let mut days = days;
        if let Some(both) = days.iter_mut().find(|row| {
            today == monday && date(row, field).unwrap() == today && row["issuesOpened"] != 0
        }) {
            let mut first = both.clone();
            for kind in KINDS {
                first[kind] = json!(0);
            }
            first["issuesOpened"] = both["issuesOpened"].take();
            both["issuesOpened"] = json!(0);
            days.push(first);
            days.sort_by_key(|row| (date(row, field).unwrap(), row["issuesOpened"] == 0));
        }
        for row in &mut days {
            let day = date(row, field).unwrap();
            let distance = (day - monday).num_days();
            row[field] = json!(if day == today && row["issuesOpened"] == 0 {
                "<today>".to_owned()
            } else if day == today + TimeDelta::days(1) {
                "<tomorrow>".to_owned()
            } else {
                format!("<monday {distance:+}>")
            });
        }
        summary["days"] = json!(days);
        summary["weekStart"] = json!("<monday>");
    }
    productivity::prepare(body);
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let setup = Setup::new().await;
    let client = &setup.client;
    let full = Person::sign_in(client, &setup.auth, "github-full", 1).await;
    let first = Person::sign_in(client, &setup.auth, "github-first", 2).await;
    let ended = Person::sign_in(client, &setup.auth, "github-ended", 3).await;
    let none = Person::sign_in(client, &setup.auth, "github-none", 4).await;
    let people = [&full, &first, &ended, &none];
    let day = Day::of(&full).await;
    let read = body(full.get(Way::App, "github/activity"), 200).await;
    let newest = read["connection"]["lastSyncedAt"].as_str().unwrap();
    let newest: DateTime<Utc> = newest.parse().unwrap();

    let mut answers = Answers::new(client, &people, newest, FIXTURE, prepare);
    // Before `setup` asks for a sync as well, because then this one would have to wait for
    // a number of seconds that depends on the machine. Of the second it shows what `setup` does.
    let path = "integrations/github/sync";
    let sync = (Way::Web, Method::POST, path, None, Value::Null);
    send(&mut answers, &[&full, &ended, &none], &day, vec![sync]).await;
    answers.reads(&READS, str::to_owned).await;
    send(&mut answers, &people, &day, steps()).await;
    answers.reads(&READS[..3], str::to_owned).await;
    for person in [&full, &first, &ended] {
        let waits: Option<String> = sqlx::query_scalar("SELECT github_test.sync_of($1)")
            .bind(person.id)
            .fetch_one(&setup.auth)
            .await
            .unwrap();
        let name = format!("The worker gets for {}", person.id);
        note(&mut answers, &name, json!(waits));
    }
    // One of the two repositories with the same name is private, and the other is not.
    let again = Person::sign_in(client, &setup.auth, "github-again", 5).await;
    let read = |(way, path)| (way, Method::GET, path, None, Value::Null);
    let pages = [READS[0], READS[4]].map(read).to_vec();
    send(&mut answers, &[&again], &day, pages).await;
    answers.compare("github", include_str!("github_answers.json"));
}
