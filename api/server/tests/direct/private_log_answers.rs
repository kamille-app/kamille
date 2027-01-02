//! What health_answers.rs leaves open about the private log: who is refused, that nobody sees
//! or changes the entries of someone else, and the edges of days and times. As there, the
//! stored answers do not name what the log is about.
use super::{
    Answers, Setup, URL,
    health::{LOG, Log},
};
use crate::direct_sharing::{Person, Way};
use chrono::{DateTime, NaiveDate, SecondsFormat, TimeDelta, Utc};
use regex::{Captures, Regex};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{sync::LazyLock, time::Duration};

const FIXTURE: &str = include_str!("private_log_answers.sql");

/// A day of the accounts whose entries are long ago.
const DAYS: (&str, &str) = ("2025-11-02", "2025-11-03");

fn call(log: &Log, verb: &str, sent: Value) -> (String, Value) {
    let name = log.tool(&format!("{verb}_")).to_owned();
    // The stored answers call this argument `<kind>` too.
    let sent = sent.to_string().replace("<kind>", &log.kind);
    (name, serde_json::from_str(&sent).unwrap())
}

/// The entries of `log-full`.
fn entry(n: u8) -> String {
    format!("c7100000-0000-4000-8000-00000000000{n}")
}

/// What the owner sends. Every time in it is long ago, or far ahead.
fn calls() -> Vec<(&'static str, Value)> {
    let list = |from: &str, to: &str| ("list", json!({"from":from,"to":to}));
    vec![
        list(DAYS.0, DAYS.1),
        list(DAYS.0, DAYS.0),
        ("list", json!({"to":DAYS.0})),
        // 92 days, and one more.
        list("2025-08-04", DAYS.1),
        list("2025-08-03", DAYS.1),
        list("2025-02-30", DAYS.1),
        list("soon", DAYS.1),
        // The first of the two times, unless an offset says which one.
        // Every new entry has a moment of its own: the list orders equal ones by their id.
        (
            "log",
            json!({"clientRequestId":" first ","time":" 2025-11-02T01:30:01 ","<kind>":1,"note":" \n "}),
        ),
        (
            "log",
            json!({"clientRequestId":"first","time":"2025-11-02T01:30:01","<kind>":1}),
        ),
        (
            "log",
            json!({"clientRequestId":"second","time":"2025-11-02T01:30:00.1239-05:00","note":"Full: \"ä\" 〛"}),
        ),
        (
            "log",
            json!({"clientRequestId":"ahead","time":"2090-01-01T00:00:00Z"}),
        ),
        ("log", json!({"clientRequestId":"blank","time":"  "})),
        ("log", json!({"clientRequestId":"day","time":"2025-11-01"})),
        (
            "log",
            json!({"clientRequestId":"month","time":"2025-13-01T10:00"}),
        ),
        ("log", json!({"note":"Full: without an id"})),
        // Each of these changes one thing and leaves the rest.
        ("update", json!({"entryId":entry(5),"<kind>":null})),
        ("update", json!({"entryId":entry(5),"note":"  "})),
        (
            "update",
            json!({"entryId":entry(4).to_uppercase(),"<kind>":2}),
        ),
        (
            "update",
            json!({"entryId":entry(7),"time":"2025-11-02T01:30"}),
        ),
        (
            "update",
            json!({"entryId":entry(7),"time":"2025-03-09T02:30"}),
        ),
        (
            "update",
            json!({"entryId":entry(7),"time":"2090-01-01T00:00:00Z"}),
        ),
        ("update", json!({"entryId":entry(7),"time":"  "})),
        ("update", json!({"entryId":entry(7),"time":null})),
        ("update", json!({"entryId":"seven","note":"Full"})),
        ("update", json!({"note":"Full"})),
        ("delete", json!({"entryId":entry(6)})),
        ("delete", json!({"entryId":entry(6)})),
        ("delete", json!({})),
        list(DAYS.0, DAYS.1),
    ]
}

/// One call of each tool that would show or change the entries of `log-full`.
fn attempts() -> [(&'static str, Value); 4] {
    [
        ("list", json!({"from":DAYS.0,"to":DAYS.1})),
        (
            "log",
            json!({"clientRequestId":"attempt","time":"2025-11-02T12:30:00Z","note":"Attempt"}),
        ),
        ("update", json!({"entryId":entry(3),"note":"Attempt"})),
        ("delete", json!({"entryId":entry(3)})),
    ]
}

struct Run<'a> {
    answers: Answers<'a>,
    auth: &'a PgPool,
    began: DateTime<Utc>,
}
impl Run<'_> {
    fn request(&self, bearer: Option<&str>, verb: &str, sent: &Value) -> RequestBuilder {
        let (name, sent) = call(&LOG, verb, sent.clone());
        let sent = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":name,"arguments":sent}});
        let request = self.answers.client.post(format!("{URL}/mcp"));
        let request = request.header("accept", "application/json, text/event-stream");
        let request = match bearer {
            Some(bearer) => request.bearer_auth(bearer),
            None => request,
        };
        request.json(&sent)
    }

    /// Call a tool, and store the answer with the name of the token.
    async fn call(&mut self, bearer: &str, verb: &str, sent: Value) {
        let request = self.request(Some(bearer), verb, &sent);
        self.answers
            .add(format!("{bearer} {verb} {sent}"), request)
            .await;
        self.tidy();
    }

    /// The body of the last answer without what is new in each run.
    fn tidy(&mut self) {
        let began = self.began;
        let body = &mut self.answers.found.last_mut().unwrap()["body"];
        if let Some(text) = body.pointer_mut("/result/content/0/text") {
            *text = opened(text.as_str().unwrap());
        }
        each(body, &|text| {
            let now = text.parse::<DateTime<Utc>>();
            if now.is_ok_and(|at| at >= began && at <= Utc::now()) {
                return "<now>".to_owned();
            }
            hidden(text)
        });
    }

    /// The same refusal for each tool, stored once.
    async fn refused(
        &mut self,
        who: &str,
        request: impl Fn(&Self, &str, &Value) -> RequestBuilder,
    ) {
        let mut same: Option<Value> = None;
        for (verb, sent) in attempts() {
            let request = request(self, verb, &sent);
            self.answers.add(format!("{who}: each tool"), request).await;
            self.tidy();
            let found = self.answers.found.pop().unwrap();
            let first = same.get_or_insert_with(|| found.clone());
            assert_eq!(*first, found, "{verb}");
        }
        self.answers.found.extend(same);
    }

    /// Every entry of these accounts, as the table has it.
    async fn rows(&mut self, after: &str) {
        let rows = sqlx::query_scalar::<_, Value>("SELECT private_log_test.rows()");
        let rows = rows.fetch_one(self.auth).await.unwrap();
        // The edges of today are in the answers. Here their times would say no more.
        let rows = rows.as_array().unwrap().iter();
        let rows: Value = rows
            .filter(|row| row["user_id"] != "log-today")
            .cloned()
            .collect();
        let mut body = json!({"rows":rows});
        each(&mut body, &|text| {
            // The table has microseconds and another form.
            match DateTime::parse_from_rfc3339(text) {
                Ok(at) => at.to_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
                Err(_) => text.to_owned(),
            }
        });
        self.answers.names.replace(&mut body);
        let name = format!("the entries after {after}");
        self.answers.found.push(json!({"request":name,"body":body}));
        self.tidy();
    }

    async fn switch(&self, person: &str, works: bool) {
        let switch = sqlx::query("SELECT private_log_test.switch($1,$2)");
        let switch = switch.bind(person).bind(works);
        switch.execute(self.auth).await.unwrap();
    }

    /// The switch is turned off after the server looked at it, and before the database does.
    async fn switched_off_meanwhile(&mut self, person: &str, verb: &str, sent: Value) {
        self.switch(person, true).await;
        let (auth, who) = (self.auth.clone(), person.to_owned());
        let off = tokio::spawn(async move {
            let off = "SELECT private_log_test.switch_off_slowly($1)";
            let off = sqlx::query_scalar::<_, bool>(off).bind(who);
            off.fetch_one(&auth).await.unwrap()
        });
        while !sqlx::query_scalar::<_, bool>("SELECT private_log_test.switching()")
            .fetch_one(self.auth)
            .await
            .unwrap()
        {
            assert!(!off.is_finished(), "the switch is off already");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let bearer = format!("{person}-writes");
        self.call(&bearer, verb, sent).await;
        assert!(off.await.unwrap(), "{verb} did not wait for the switch");
        let answer = self.answers.found.last_mut().unwrap();
        let name = answer["request"].as_str().unwrap();
        answer["request"] = json!(format!("{name}, switched off meanwhile"));
        // Before the change, the server itself would have said so in another way.
        let text = answer["body"]["result"].to_string();
        assert!(text.contains("Tool not found."), "{text}");
    }

    /// The list without dates, and at the edges that depend on today.
    async fn today(&mut self, person: &Person<'_>) {
        let first = self.answers.found.len();
        let bearer = format!("{}-writes", person.id);
        let zone = TimeDelta::hours({
            let request = self.request(Some(&bearer), "list", &json!({}));
            let answer: Value = request.send().await.unwrap().json().await.unwrap();
            let text = answer["result"]["content"][0]["text"].as_str().unwrap();
            // The sign in the name of such a zone is the other way round.
            match opened(text)["data"]["timeZone"].as_str().unwrap() {
                "Etc/GMT+12" => -12,
                "Etc/GMT-14" => 14,
                zone => panic!("{zone}"),
            }
        });
        let today = (Utc::now() + zone).date_naive();
        let day = |days: i64| (today + TimeDelta::days(days)).to_string();
        for (from, to) in [
            (None, None),
            (None, Some(-1)),
            (Some(0), None),
            (Some(-91), None),
            (Some(-92), None),
            (Some(1), None),
            (Some(1), Some(1)),
        ] {
            let mut sent = json!({});
            for (name, days) in [("from", from), ("to", to)] {
                if let Some(days) = days {
                    sent[name] = json!(day(days));
                }
            }
            self.call(&bearer, "list", sent).await;
        }
        // Five minutes ahead are allowed, for a clock that is fast.
        let now = Utc::now();
        let ahead = |minutes: i64| {
            let at = now + TimeDelta::minutes(minutes);
            at.to_rfc3339_opts(SecondsFormat::Millis, true)
        };
        let (soon, late) = (ahead(3), ahead(60));
        let sent = json!({"clientRequestId":"soon","time":soon,"note":"Soon"});
        self.call(&bearer, "log", sent.clone()).await;
        self.call(&bearer, "log", sent).await;
        let sent = json!({"clientRequestId":"late","time":late});
        self.call(&bearer, "log", sent).await;
        let sent = json!({"entryId":"c7400000-0000-4000-8000-000000000001","time":late});
        self.call(&bearer, "update", sent).await;

        let local = |text: &str| {
            let at = text.parse::<DateTime<Utc>>().ok()? + zone;
            Some((
                at.format("%Y-%m-%d").to_string(),
                at.format("%H:%M").to_string(),
            ))
        };
        let soon_here = local(&soon).unwrap();
        for answer in &mut self.answers.found[first..] {
            // The day and time of an entry are those of its moment where the account lives.
            for path in ["entry", "entries/0", "entries/1", "entries/2", "entries/3"] {
                let path = format!("/body/result/content/0/text/data/{path}");
                let Some(entry) = answer.pointer_mut(&path) else {
                    continue;
                };
                let (day, time) = local(entry["occurredAt"].as_str().unwrap()).unwrap();
                assert_eq!(
                    (&entry["localDate"], &entry["localTime"]),
                    (&json!(day), &json!(time))
                );
                if entry["occurredAt"] == soon {
                    entry["localTime"] = json!("<in 3 min>");
                }
            }
            each(answer, &|text| {
                let text = text
                    .replace(
                        &format!("{} {}", soon_here.0, soon_here.1),
                        "<today> <in 3 min>",
                    )
                    .replace(&soon, "<in 3 min>")
                    .replace(&late, "<in 60 min>")
                    .replace("Etc/GMT+12", "<zone>")
                    .replace("Etc/GMT-14", "<zone>");
                // What is near today has a fixed distance to it, and the rest a fixed date.
                if let Some((day, time)) = local(&text)
                    && named(today, &day) != day
                {
                    return format!("{} {time} in the zone", named(today, &day));
                }
                static DATE: LazyLock<Regex> =
                    LazyLock::new(|| Regex::new(r"\d{4}-\d\d-\d\d").unwrap());
                DATE.replace_all(&text, |found: &Captures| named(today, &found[0]))
                    .into_owned()
            });
        }
    }
}

/// How far a day is from today.
fn named(today: NaiveDate, day: &str) -> String {
    match (day.parse::<NaiveDate>().unwrap() - today).num_days() {
        0 => "<today>".into(),
        days if days.abs() <= 130 => format!("<today {days:+}>"),
        _ => day.into(),
    }
}

/// A tool answers with a line for people, and with data between two marks that have a number
/// of their own. Nothing in the data can look like a mark. Each day is one line here.
fn opened(text: &str) -> Value {
    static DATA: LazyLock<Regex> = LazyLock::new(|| {
        let mark = "content ([0-9a-f]{12})⟧";
        Regex::new(&format!(
            "^([^\n]*)\nData:\n⟦{mark}\n([^\n⟦⟧〚〛]*)\n⟦/{mark}$"
        ))
        .unwrap()
    });
    let Some(found) = DATA.captures(text).filter(|found| found[2] == found[4]) else {
        return json!(text);
    };
    let mut data: Value = serde_json::from_str(&found[3]).unwrap();
    if let Some(days) = data.get_mut("days").and_then(Value::as_array_mut) {
        for day in days {
            assert_eq!(day.as_object().unwrap().len(), 2, "{day}");
            *day = json!(format!(
                "{}: {}",
                day["date"].as_str().unwrap(),
                day["count"]
            ));
        }
    }
    json!({"told":found[1],"data":data})
}

/// The names of the tools, of their number, its column and the switch say what the log is about.
fn hidden(text: &str) -> String {
    let noun = LOG.tool("list_").split_once('_').unwrap().1;
    let switch = format!("{}_tracking", noun.trim_end_matches('s'));
    let column = LOG.kind.replace('T', "_t");
    let text = LOG.hide(text).replace(&column, "<kind>");
    text.replace(&switch, "<private log>")
}

/// Change every text, and the names of fields as `hidden` does.
fn each(value: &mut Value, change: &impl Fn(&str) -> String) {
    match value {
        Value::String(text) => *text = change(text),
        Value::Array(items) => items.iter_mut().for_each(|item| each(item, change)),
        Value::Object(fields) => {
            let all = std::mem::take(fields).into_iter();
            *fields = all
                .map(|(name, mut item)| {
                    each(&mut item, change);
                    (hidden(&name), item)
                })
                .collect();
        }
        _ => {}
    }
}

/// Of the week and of the profile, leave only what the switch decides.
fn prepare(body: &mut Value) {
    if let Some(days) = body.get("days").and_then(Value::as_array) {
        let mut days = days.clone();
        for day in &mut days {
            let fields = day.as_object_mut().unwrap();
            fields.retain(|name, _| ["date", "privateCounter"].contains(&name.as_str()));
            if let Some(label) = day.pointer_mut("/privateCounter/label") {
                *label = json!("<private log>");
            }
        }
        *body = json!({"days":days});
    } else if let Some(features) = body.get("features") {
        *body = json!({"features":features});
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let setup = Setup::new().await;
    let (client, auth) = (&setup.client, &setup.auth);
    let mut people = vec![];
    for id in ["log-full", "log-other", "log-off", "log-today"] {
        people.push(Person::sign_in(client, auth, id, 1).await);
    }
    let [full, other, off, today] = &people[..] else {
        unreachable!()
    };
    // No time of the fixture is counted from another one, and no number is one of this year.
    let long_ago = "1900-01-01T00:00:00Z".parse().unwrap();
    let mut run = Run {
        answers: Answers::new(client, &[], long_ago, FIXTURE, prepare),
        auth,
        began: Utc::now(),
    };
    run.rows("nothing").await;

    // Nobody without a token that works. The two of a session are not for assistants.
    run.refused("nobody", |run, verb, sent| run.request(None, verb, sent))
        .await;
    let cookie = |run: &Run<'_>, verb: &str, sent: &Value| {
        // `send` has the cookie, and the address of the website instead of this one.
        let signed = full.get(Way::Web, "me").build().unwrap();
        let request = run.request(None, verb, sent);
        request.header("cookie", signed.headers()["cookie"].clone())
    };
    run.refused("log-full on the website", cookie).await;
    let session = |run: &Run<'_>, verb: &str, sent: &Value| {
        let signed = full.get(Way::App, "me").build().unwrap();
        let request = run.request(None, verb, sent);
        request.header("authorization", signed.headers()["authorization"].clone())
    };
    run.refused("log-full in the app", session).await;
    for bearer in [
        "log-full-unknown",
        "log-full-expired",
        "log-full-revoked",
        "log-full-unused",
    ] {
        run.refused(bearer, |run, verb, sent| {
            run.request(Some(bearer), verb, sent)
        })
        .await;
    }
    // A token that reads has only the list. Without the switch there is no tool at all, and
    // the entries from before stay hidden.
    for bearer in ["log-full-reads", "log-off-writes", "log-off-reads"] {
        for (verb, sent) in attempts() {
            run.call(bearer, verb, sent).await;
        }
    }
    let own = json!({"entryId":"c7300000-0000-4000-8000-000000000001"});
    run.call("log-off-writes", "delete", own).await;
    // The database refuses them too, if the server ever lets one pass.
    for (bearer, tools) in [("log-full-reads", 1..), ("log-off-writes", 0..)] {
        for (verb, sent) in &attempts()[tools] {
            let directly = "SELECT private_log_test.directly($1,$2,$3)";
            let directly = sqlx::query_scalar::<_, Value>(directly);
            let directly = directly.bind(bearer).bind(*verb).bind(sent);
            let answer = directly.fetch_one(auth).await.unwrap();
            assert_eq!(
                answer,
                json!({"error":"Tool not found."}),
                "{bearer} {verb}"
            );
        }
    }
    let id = "c7900000-0000-4000-8000-000000000001";
    for action in ["log", "undo"] {
        let sent = json!({"action":action,"requestId":id});
        let request = off.send(Way::Web, Method::POST, "training-week", sent);
        let name = format!("log-off {action} on the dashboard");
        run.answers.add(name, request).await;
    }
    for person in [full, off] {
        for (way, path) in [
            (Way::Web, "training-week?week=2025-11-02"),
            (Way::App, "me"),
        ] {
            let name = format!("{} GET {}", person.id, Answers::url(way, path));
            run.answers.add(name, person.get(way, path)).await;
            run.tidy();
        }
    }
    run.rows("those who are refused").await;

    // A friend with the same switch sees and changes only its own.
    for (verb, sent) in attempts() {
        run.call("log-other-writes", verb, sent).await;
    }
    // The id of a call belongs to the account.
    let same = json!({"clientRequestId":entry(1),"time":"2025-11-03T12:00:00Z"});
    run.call("log-other-writes", "log", same).await;
    run.rows("those of a friend").await;

    let same = json!({"clientRequestId":entry(1),"time":"2025-11-03T12:00:00Z"});
    run.call("log-full-writes", "log", same).await;
    for (verb, sent) in calls() {
        run.call("log-full-writes", verb, sent).await;
    }
    // A token from the settings may do everything.
    for (verb, sent) in attempts() {
        run.call("log-full-settings", verb, sent).await;
    }
    // Nobody knows the zone of this one.
    for (verb, sent) in [
        ("list", json!({"from":DAYS.0,"to":DAYS.1})),
        (
            "log",
            json!({"clientRequestId":"one","time":"2025-11-02T01:30"}),
        ),
    ] {
        run.call("log-nowhere-writes", verb, sent).await;
    }
    run.rows("those of the owner").await;

    // Switched off while a token still works, and on again.
    for (verb, sent) in attempts() {
        run.switched_off_meanwhile(other.id, verb, sent).await;
    }
    for (verb, sent) in attempts() {
        run.call("log-other-writes", verb, sent).await;
    }
    run.switch(other.id, true).await;
    let (verb, sent) = attempts()[0].clone();
    run.call("log-other-writes", verb, sent).await;
    run.rows("the switch").await;

    run.today(today).await;

    for refuse in [true, false] {
        let query = sqlx::query("SELECT private_log_test.refuse($1)").bind(refuse);
        query.execute(auth).await.unwrap();
        if refuse {
            for (verb, sent) in attempts() {
                let who = "log-other-writes".to_owned();
                let request = run.request(Some(&who), verb, &sent);
                let name = format!("{who} {verb}, which the database refuses");
                run.answers.add(name, request).await;
                run.tidy();
            }
        }
    }

    nobody_sees_full(&run.answers.found);
    run.answers
        .compare("private_log", include_str!("private_log_answers.json"));
}

/// Only the tokens of the owner that work show its entries, and nothing names the log.
fn nobody_sees_full(found: &[Value]) {
    let noun = LOG.names[0].split_once('_').unwrap().1;
    let word = noun.split('_').next().unwrap();
    let kind = LOG.kind.split('T').next().unwrap();
    let all = json!(found).to_string().to_lowercase();
    assert!(
        !all.contains(word) && !all.contains(kind),
        "An answer names the private log."
    );
    for answer in found {
        let request = answer["request"].as_str().unwrap();
        let owner = ["log-full-reads ", "log-full-writes ", "log-full-settings "];
        if owner.iter().any(|who| request.starts_with(who)) || request.starts_with("the entries") {
            continue;
        }
        let body = answer["body"].to_string();
        for of_full in ["Full:", "c7100000"] {
            assert!(!body.contains(of_full), "{request}: {body}");
        }
    }
}
