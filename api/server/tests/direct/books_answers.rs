//! Every answer about books, whole: the shelves, the reads, the statistics, the search and
//! the connection to Hardcover, for an account with a full shelf, a friend, a stranger, one
//! whose last sync failed, one with nothing, and without a sign-in. Also where others see
//! the books: the dashboard, the charts and the feed.
//!
//! Hardcover does not answer here, and what needs it is in `tests/connections/books.rs`.
use super::{super::ORIGIN, Answers, Setup, URL, Write};
use crate::direct_sharing::{Person, Way};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike, Utc, Weekday};
use regex::{Captures, Regex};
use reqwest::Method;
use serde_json::{Value, json};
use std::sync::{LazyLock, OnceLock};

/// The newest row of the fixture, and how many hours the reader is ahead of UTC.
static CLOCK: OnceLock<(NaiveDateTime, i64)> = OnceLock::new();

const SHELVES: &[(Way, &str)] = &[
    (Way::Web, "reading/entries"),
    (Way::Web, "reading/entries?status="),
    (Way::Web, "reading/entries?status=currently_reading"),
    (Way::Web, "reading/entries?status=ignored"),
    (Way::Web, "reading/entries?status=finished"),
    (
        Way::Web,
        "reading/entries/be100000-0000-4000-8000-000000000003",
    ),
    (
        Way::Web,
        "reading/entries/BE100000-0000-4000-8000-000000000010",
    ),
    (
        Way::Web,
        "reading/entries/be100000-0000-4000-8000-000000000011",
    ),
    (
        Way::Web,
        "reading/entries/be200000-0000-4000-8000-000000000003",
    ),
    (Way::Web, "reading/entries/3"),
    (Way::App, "books"),
    (Way::App, "books?status=reading,paused"),
    (Way::App, "books?status=read&sort=title&limit=2"),
    (Way::App, "books?status=ignored"),
    (Way::App, "books?sort=pages&limit=0&cursor=x"),
    (Way::App, "books?limit=101"),
    (Way::App, "books/880001"),
    (Way::App, "books/880003"),
    (Way::App, "books/880005"),
    (Way::App, "books/880010"),
    (Way::App, "books/880011"),
    (Way::App, "books/880101"),
    (Way::App, "books/0880001"),
];
const NUMBERS: &[(Way, &str)] = &[
    (Way::App, "books/counts"),
    (Way::App, "books/stats"),
    (Way::App, "books/stats?year=2024"),
    (Way::App, "books/stats?year=2023"),
    (Way::App, "books/stats?year=2022"),
    (Way::App, "books/stats?year=24"),
    (Way::App, "books/statistics"),
    (
        Way::App,
        "books/statistics?interval=month&from=2023-12-31&to=2024-03-05",
    ),
    (Way::App, "books/statistics?from=2024-02-20&to=2024-03-10"),
    (
        Way::App,
        "books/statistics?interval=day&from=2024-03-04&to=2024-03-07",
    ),
    (Way::App, "books/statistics?interval=day"),
    (
        Way::App,
        "books/statistics?interval=year&from=2024-3-4&to=never",
    ),
    (
        Way::Web,
        "analytics/areas?area=reading&from=2023-12-31T00:00:00Z&to=2024-03-05T23:59:59Z&granularity=month&tz=UTC",
    ),
    (
        Way::Web,
        "analytics/areas?area=reading&from=2024-01-01T00:00:00Z&to=2024-03-10T23:59:59Z&granularity=week&fill=data&tz=UTC",
    ),
];
/// What all five accounts are asked. They differ in their connection.
const CONNECTION: &[(Way, &str)] = &[
    (Way::App, "books/connection"),
    (Way::App, "books/syncs"),
    (Way::App, "books/syncs?include=all"),
    (Way::App, "books/syncs?include=none"),
    (Way::App, "home/media"),
    (Way::Web, "dashboard/media"),
    (Way::Web, "reading/catalog"),
];
const SEARCH: &[(Way, &str)] = &[
    (Way::Web, "reading/search?q=%20QUILLWORT%20"),
    (Way::Web, "reading/search?q=qwz"),
    (Way::Web, "reading/search?q=quillwort&source=provider"),
    (Way::Web, "reading/search?q=quillwort%20ponds"),
    (Way::Web, "reading/search?q=zebrawood"),
    (Way::Web, "reading/search?q=qwz_"),
    (Way::Web, "reading/search?q=978-0000880011"),
    (Way::Web, "reading/search?q=no%20such%20book"),
    (Way::Web, "reading/search?q=%20"),
    (Way::App, "books/search?q=quillwort"),
    (Way::App, "books/search?q=%20"),
];
/// The updates of the first account, by what stands in the way of showing them.
const POSTS: [(&str, &str); 15] = [
    ("01:started", "for friends"),
    ("01:finished", "not finished"),
    ("02:started", "no day"),
    ("03:finished", "the last finish, with the review"),
    ("04:finished", "an earlier finish"),
    ("05:started", "for everybody"),
    ("05:finished", "only the month is known"),
    ("06:finished", "private"),
    ("08:finished", "imported"),
    ("09:started", "for everybody, paused"),
    ("10:started", "not finished for good"),
    ("10:finished", "a finish that is none"),
    ("11:finished", "ignored"),
    ("12:finished", "removed"),
    ("13:finished", "hidden by an admin"),
];

/// A time of the fixture as its distance to the newest, to the microsecond. A time of the
/// clock is `<now>`.
fn moment(text: &str) -> String {
    let (newest, _) = CLOCK.get().unwrap();
    let plain = text.trim_end_matches('Z').replace(' ', "T");
    let at: NaiveDateTime = plain.parse().unwrap();
    if (Utc::now().naive_utc() - at).abs() < Duration::minutes(20) {
        return "<now>".into();
    }
    let distance = (at - *newest).num_microseconds().unwrap();
    let minutes = (distance as f64 / 60e6).round() as i64;
    match distance - minutes * 60_000_000 {
        _ if minutes.abs() > 30 * 24 * 60 => text.into(),
        0 => format!("<newest {minutes:+} min>"),
        rest => format!("<newest {minutes:+} min {rest:+} us>"),
    }
}

/// Today is another day for the first account than for the others, who have no zone.
fn day(text: &str) -> Option<&'static str> {
    let (_, hours) = CLOCK.get().unwrap();
    let now = Utc::now().naive_utc();
    let is = |at: NaiveDateTime| at.date().to_string() == text;
    if is(now) {
        Some("<today>")
    } else if is(now + Duration::hours(*hours)) {
        Some("<today where the reader lives>")
    } else {
        None
    }
}

fn text(text: &str) -> String {
    static MOMENT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(\.\d+)?Z?").unwrap());
    static DAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d{4}-\d\d-\d\d").unwrap());
    let named = MOMENT.replace_all(text, |found: &Captures| moment(&found[0]));
    let named = DAY.replace_all(&named, |found: &Captures| {
        day(&found[0]).map_or_else(|| found[0].to_owned(), str::to_owned)
    });
    // A signed address has its time and its signature behind the path.
    match named.split_once("?X-Amz-") {
        Some((path, _)) => format!("{path}?<signed>"),
        None => named.into_owned(),
    }
}

/// The only two rows that no order of the website and of the dashboard tells apart. The
/// dashboard of the app has the number of the book instead.
fn tied(list: &mut [Value]) {
    for (first, second) in [
        (
            "be100000-0000-4000-8000-000000000005",
            "be100000-0000-4000-8000-000000000006",
        ),
        ("880005", "880006"),
    ] {
        let at = |id: &str| list.iter().position(|row| row["id"] == id);
        if let (Some(first), Some(second)) = (at(first), at(second))
            && first == second + 1
        {
            list.swap(first, second);
        }
    }
}

fn prepare(body: &mut Value) {
    if let Some(all) = body.as_object_mut() {
        if let Some(Value::Array(list)) = all.get_mut("entries") {
            tied(list);
        }
        if let Some(books) = all.get_mut("books") {
            if let Some(Value::Array(list)) = books.get_mut("finished") {
                tied(list);
            }
            // Films, shows and music are not books.
            all.remove("watching");
            all.remove("music");
        }
        // Every week since the first finish, up to today. Only those with a book stay the
        // same.
        let to = all.get("to").and_then(Value::as_str);
        let today = to.filter(|to| day(to).is_some()).map(str::to_owned);
        if let (Some(today), Some(Value::Array(points))) = (today, all.get_mut("series")) {
            let today: NaiveDate = today.parse().unwrap();
            let week = today.week(Weekday::Mon).first_day().to_string();
            points.retain(|point| point["finishedCount"] != 0);
            for point in points.iter_mut().filter(|point| point["date"] == week) {
                point["date"] = json!("<this week>");
            }
        }
        let (now, (_, hours)) = (Utc::now().naive_utc(), CLOCK.get().unwrap());
        let years = [now.year(), (now + Duration::hours(*hours)).year()];
        if years
            .map(|year| json!(year))
            .contains(&all.get("year").cloned().unwrap_or_default())
        {
            all.insert("year".into(), json!("<this year>"));
        }
    }
    named(body);
}

fn named(value: &mut Value) {
    match value {
        Value::String(raw) => *raw = text(raw),
        Value::Array(items) => items.iter_mut().for_each(named),
        Value::Object(fields) => {
            for (name, value) in fields {
                if name == "nextCursor"
                    && let Some(raw) = value.as_str()
                {
                    let inside = URL_SAFE_NO_PAD.decode(raw).unwrap();
                    *value = json!(String::from_utf8(inside).unwrap());
                }
                named(value);
            }
        }
        _ => {}
    }
}

/// Every id of the fixture, which makes them from their parts.
fn known() -> &'static str {
    let mut ids = String::new();
    for kind in ["be1", "be2", "be3", "be4", "b51", "b52", "b53", "bb0"] {
        for n in 0..=40 {
            ids += &format!("{kind}00000-0000-4000-8000-{n:012} ");
            ids += &format!("{kind}00000-0000-4000-8000-{:012} ", 100 + n);
        }
    }
    for kind in ["bf0", "b91", "b92", "b93", "b94", "b96"] {
        for n in 1..=9 {
            ids += &format!("{kind}00000-0000-4000-8000-{n:012} ");
        }
    }
    // Those of the requests are in this file, except for the last part of the keys.
    for kind in ["b0", "b1"] {
        for n in 0..16 {
            ids += &format!("{kind}000000-0000-4000-8000-00000000000{n:x} ");
        }
    }
    String::leak(ids + include_str!("books_answers.rs"))
}

fn key(n: u8) -> Option<&'static str> {
    let (sixteens, rest) = (n / 16, n % 16);
    Some(format!("b{sixteens}000000-0000-4000-8000-00000000000{rest:x}").leak())
}
fn entry(n: u8) -> String {
    format!("reading/entries/be100000-0000-4000-8000-0000000000{n:02}")
}
fn read(n: u8) -> String {
    format!("b5100000-0000-4000-8000-0000000000{n:02}")
}

/// The changes of the app. Each refusal leaves its key free for the next try.
fn app_changes() -> Vec<Write> {
    let app = |n: Option<u8>, method: Method, path: &str, sent: Value| {
        (
            Way::App,
            method,
            &*format!("books/{path}").leak(),
            n.and_then(key),
            sent,
        )
    };
    let status = |n, book: u32, sent| app(Some(n), Method::PUT, &format!("{book}/status"), sent);
    let progress =
        |n, book: u32, sent| app(Some(n), Method::PUT, &format!("{book}/progress"), sent);
    let edit = |n, book: u32, sent| app(Some(n), Method::PATCH, &book.to_string(), sent);
    let add = |n, book: u32, sent| app(Some(n), Method::POST, &format!("{book}/reads"), sent);
    let correct = |n, book: u32, k, sent| {
        app(
            Some(n),
            Method::PATCH,
            &format!("{book}/reads/{}", read(k)),
            sent,
        )
    };
    let remove = |n, path: &str| app(Some(n), Method::DELETE, path, Value::Null);
    let (new, other) = (
        "b5a00000-0000-4000-8000-000000000001",
        "b5a00000-0000-4000-8000-000000000002",
    );
    vec![
        // A book that waits is begun, and a key belongs to one request.
        app(
            None,
            Method::PUT,
            "880008/status",
            json!({"status":"reading","date":null}),
        ),
        status(1, 880008, json!({"status":"reading","date":null})),
        status(1, 880008, json!({"status":"reading","date":null})),
        status(1, 880008, json!({"status":"paused","date":null})),
        status(2, 880008, json!({"status":"read","date":null})),
        status(
            2,
            880008,
            json!({"status":"read","date":"2024-04-01","version":1}),
        ),
        status(
            2,
            880008,
            json!({"status":"read","date":"2024-04-01","version":2}),
        ),
        status(3, 880001, json!({"status":"paused","date":null})),
        status(4, 880001, json!({"status":"reading","date":"2024-02-02"})),
        status(5, 880005, json!({"status":"reading","date":"2024-05-01"})),
        status(6, 880013, json!({"status":"did_not_finish","date":null})),
        // It has been paused since another day.
        status(19, 880007, json!({"status":"paused","date":"2024-06-01"})),
        status(7, 880001, json!({"status":"finished","date":null})),
        status(7, 880001, json!({"status":"read"})),
        status(7, 880001, json!({"status":"read","date":"2024-02-30"})),
        // How far a book is, in each unit.
        progress(7, 880001, json!({"unit":"page","value":100})),
        progress(8, 880001, json!({"unit":"percent","value":33.33})),
        progress(9, 880001, json!({"unit":"second","value":1200})),
        progress(10, 880001, json!({"unit":"page","value":1,"readVersion":1})),
        progress(10, 880003, json!({"unit":"page","value":1})),
        progress(10, 880001, json!({"unit":"page","value":1.5})),
        progress(10, 880001, json!({"unit":"chapter","value":1})),
        // What a person says about a book.
        edit(
            10,
            880003,
            json!({"rating":3.5,"review":" A new review ","privateNotes":"Mine","isOwned":true,
            "reviewHasSpoilers":false,"visibility":"public","addedOn":"2024-01-31"}),
        ),
        edit(
            11,
            880003,
            json!({"rating":null,"review":null,"privateNotes":" ","visibility":"private"}),
        ),
        edit(12, 880003, json!({"rating":4.25})),
        edit(12, 880003, json!({"rating":4,"version":1})),
        edit(12, 880003, json!({"version":1})),
        edit(12, 880012, json!({"visibility":"friends"})),
        edit(20, 880013, json!({"visibility":"friends"})),
        edit(12, 880012, json!({"visibility":"private","rating":2.5})),
    ]
    .into_iter()
    .chain([
        // Reads of their own. The new id can belong to only one person.
        add(
            13,
            880003,
            json!({"id":new,"startedOn":"2022-01-01","finishedOn":"2022-01-20"}),
        ),
        add(
            13,
            880003,
            json!({"id":new,"startedOn":"2022-01-01","finishedOn":"2022-01-20"}),
        ),
        add(
            14,
            880003,
            json!({"id":new,"startedOn":"2022-02-01","finishedOn":"2022-02-20"}),
        ),
        add(
            14,
            880001,
            json!({"id":other,"startedOn":"2024-01-01","finishedOn":null}),
        ),
        add(
            14,
            880003,
            json!({"id":other,"startedOn":null,"finishedOn":"2022-03-20","bookVersion":1}),
        ),
        add(
            14,
            880003,
            json!({"id":"4","startedOn":null,"finishedOn":null}),
        ),
        correct(14, 880003, 3, json!({"finishedOnPrecision":"month"})),
        correct(15, 880003, 3, json!({"pausedOn":"2024-03-01"})),
        correct(15, 880003, 3, json!({"startedOn":"2023-05-01","version":1})),
        correct(15, 880003, 9, json!({"startedOn":"2023-05-01"})),
        correct(15, 880001, 1, json!({"finishedOnPrecision":"day"})),
        correct(15, 880003, 3, json!({"finishedOn":null})),
        remove(0, &format!("880003/reads/{}?version=1", read(4))),
        remove(0, &format!("880003/reads/{}?version=01", read(4))),
        remove(0, &format!("880003/reads/{}", read(4))),
        remove(0, &format!("880003/reads/{}", read(4))),
    ])
    .collect()
}

/// The rest of the keys, for the removals. A key has one meaning for an account.
fn app_removals() -> Vec<Write> {
    let remove = |n: char, path: &str| {
        let key = &*format!("b1000000-0000-4000-8000-00000000000{n}").leak();
        let path = &*format!("books/{path}").leak();
        (Way::App, Method::DELETE, path, Some(key), Value::Null)
    };
    vec![
        remove('1', "880002?version=99"),
        remove('1', "880002?version=2"),
        remove('1', "880002?version=2"),
        remove('1', "880002"),
        remove('2', "880002"),
        remove('2', "880101"),
        remove('2', "first"),
    ]
}

/// The changes of the website. They have no key, so the same one twice is two changes.
fn web_changes() -> Vec<Write> {
    let web =
        |method: Method, path: String, sent: Value| (Way::Web, method, &*path.leak(), None, sent);
    let edit = |n, sent| web(Method::PATCH, entry(n), sent);
    let correct = |k, sent| web(Method::PATCH, format!("reading/sessions/{}", read(k)), sent);
    let begin = |n, sent| web(Method::POST, format!("{}/sessions", entry(n)), sent);
    vec![
        edit(7, json!({"status":"currently_reading"})),
        edit(7, json!({"status":"paused"})),
        edit(7, json!({"status":"read","finishedOn":null})),
        edit(7, json!({"status":"read"})),
        edit(9, json!({"status":"read","finishedOn":"2024-06-01"})),
        edit(
            4,
            json!({"rating":3.5,"review":" From the website ","privateNotes":"","owned":true,
            "reviewHasSpoilers":true,"visibility":"followers","addedOn":"2024-02-29","ratingHalves":2}),
        ),
        edit(4, json!({"rating":null,"expectedVersion":1})),
        edit(4, json!({"rating":null,"expectedVersion":2})),
        edit(4, json!({"rating":4.6})),
        // So near to four stars that it is four.
        edit(13, json!({"rating":4.0000000001})),
        edit(4, json!({"status":"paused","finishedOn":"2024-01-01"})),
        edit(4, json!({"expectedVersion":1})),
        edit(4, json!({})),
        edit(12, json!({"visibility":"public"})),
        edit(11, json!({"rating":1})),
        begin(5, json!({})),
        begin(4, json!({})),
        begin(
            6,
            json!({"startedOn":"2024-07-01","finishedOn":"2024-07-02","editionId":9}),
        ),
        begin(
            6,
            json!({"startedOn":"2024-07-01","finishedOn":"2024-07-02","editionId":9}),
        ),
        begin(6, json!({"finishedOn":"2024-07-03","expectedVersion":1})),
        begin(6, json!({"startedOn":"July"})),
        correct(
            14,
            json!({"progressPercent":12.345,"progressPages":5,"progressSeconds":null}),
        ),
        correct(14, json!({"progressPages":6,"expectedVersion":1})),
        correct(
            14,
            json!({"startedOn":"2024-12-30","finishedOn":"2025-01-02","finishPrecision":1}),
        ),
        correct(6, json!({"startedOn":null,"pausedOn":null})),
        correct(8, json!({"progressPercent":101})),
        correct(8, json!({"expectedVersion":1})),
        correct(99, json!({"progressPages":1})),
        web(
            Method::DELETE,
            format!("reading/sessions/{}?version=7", read(8)),
            Value::Null,
        ),
        web(
            Method::DELETE,
            format!("reading/sessions/{}?version=1", read(8)),
            Value::Null,
        ),
        web(
            Method::DELETE,
            format!("reading/sessions/{}", read(8)),
            Value::Null,
        ),
        web(
            Method::DELETE,
            format!("{}?version=x", entry(6)),
            Value::Null,
        ),
        web(Method::DELETE, entry(6), Value::Null),
        web(Method::DELETE, entry(6), Value::Null),
        web(Method::DELETE, "reading/entries/first".into(), Value::Null),
        web(
            Method::POST,
            "reading/entries".into(),
            json!({"hardcoverBookId":0}),
        ),
        web(
            Method::POST,
            "reading/entries".into(),
            json!({"hardcoverBookId":880101,"status":"paused","finishedOn":"2024-01-01"}),
        ),
    ]
}

/// Every page of a list. The address of the next one is in the one before it.
async fn pages(answers: &mut Answers<'_>, person: &Person<'_>, way: Way, path: &str) {
    let (mut more, mut number) = (String::new(), 1);
    loop {
        let path = format!("{path}{more}");
        let shown = path.split("&cursor=").next().unwrap();
        let name = format!(
            "{} GET {} (page {number})",
            person.id,
            Answers::url(way, shown)
        );
        let page: Value = person
            .get(way, &path)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        answers.add(name, person.get(way, &path)).await;
        let Some(next) = page["nextCursor"].as_str() else {
            break;
        };
        (more, number) = (format!("&cursor={next}"), number + 1);
        assert!(number < 12, "{path} does not end");
    }
}

/// Keep what a change of the shelf writes, which no answer shows.
async fn rows(answers: &mut Answers<'_>, setup: &Setup, person: &Person<'_>) {
    let mut rows: Value = sqlx::query_scalar("SELECT books_test.rows($1)")
        .bind(person.id)
        .fetch_one(&setup.auth)
        .await
        .unwrap();
    named(&mut rows);
    answers.names.replace(&mut rows);
    answers.found.push(json!({"rows of":person.id,"rows":rows}));
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    // A day ends somewhere at every full hour, and no day may end in between.
    while Utc::now().minute() >= 57 {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    let setup = Setup::new().await;
    let client = &setup.client;
    let (newest, hours): (NaiveDateTime, i32) = sqlx::query_as("SELECT * FROM books_test.clock()")
        .fetch_one(&setup.auth)
        .await
        .unwrap();
    CLOCK.set((newest, hours.into())).unwrap();
    let reader = Person::sign_in(client, &setup.auth, "books-reader", 1).await;
    let friend = Person::sign_in(client, &setup.auth, "books-friend", 2).await;
    let stranger = Person::sign_in(client, &setup.auth, "books-stranger", 3).await;
    let failed = Person::sign_in(client, &setup.auth, "books-failed", 4).await;
    let empty = Person::sign_in(client, &setup.auth, "books-empty", 5).await;
    let interrupted = Person::sign_in(client, &setup.auth, "books-interrupted", 6).await;
    let all = [&reader, &friend, &stranger, &failed, &empty, &interrupted];
    let owners = [&reader, &friend, &empty];
    let searching = [&reader, &stranger, &empty];

    let mut answers = Answers::new(client, &owners, newest.and_utc(), known(), prepare);
    answers.reads(SHELVES, str::to_owned).await;
    for sort in ["updated", "added", "finished", "title"] {
        let path = format!("books?sort={sort}&limit=3");
        pages(&mut answers, &reader, Way::App, &path).await;
    }
    answers.reads(NUMBERS, str::to_owned).await;
    answers.people = &all;
    answers.reads(CONNECTION, str::to_owned).await;
    pages(
        &mut answers,
        &reader,
        Way::App,
        "books/syncs?include=all&limit=2",
    )
    .await;
    answers.people = &searching;
    answers.reads(SEARCH, str::to_owned).await;

    for person in [&reader, &friend, &stranger] {
        pages(&mut answers, person, Way::App, "feed?timeZone=UTC&limit=50").await;
        answers
            .add(
                format!("{} GET /api/feed?tz=UTC", person.id),
                person.get(Way::Web, "feed?tz=UTC"),
            )
            .await;
        for (post, why) in POSTS {
            let path = format!("posts/book:b5100000-0000-4000-8000-0000000000{post}?timeZone=UTC");
            let name = format!("{} GET /api/v1/{path} ({why})", person.id);
            answers.add(name, person.get(Way::App, &path)).await;
        }
    }
    for person in [&friend, &stranger] {
        for (way, path) in [
            (Way::App, "profiles/books-reader"),
            (Way::App, "profiles/books-reader/posts?timeZone=UTC"),
            (Way::Web, "social/profile/books-reader"),
        ] {
            let name = format!("{} GET {}", person.id, Answers::url(way, path));
            answers.add(name, person.get(way, path)).await;
        }
    }

    answers.people = &owners;
    for changes in [app_changes(), app_removals(), web_changes()] {
        answers.writes(&changes).await;
        for person in [&reader, &friend, &stranger, &empty] {
            rows(&mut answers, &setup, person).await;
        }
    }
    for (way, path) in [
        (Way::App, "books?sort=finished"),
        (Way::App, "books/counts"),
        (Way::App, "books/stats"),
        (Way::App, "books/statistics"),
        (Way::App, "home/media"),
    ] {
        answers.reads(&[(way, path)], str::to_owned).await;
    }
    pages(
        &mut answers,
        &friend,
        Way::App,
        "feed?timeZone=UTC&limit=50",
    )
    .await;

    for (method, url) in [
        (Method::PUT, "/api/v1/books/880001/status"),
        (Method::PUT, "/api/v1/books/880001/progress"),
        (Method::PATCH, "/api/v1/books/880001"),
        (Method::DELETE, "/api/v1/books/880001"),
        (Method::POST, "/api/v1/books/880001/reads"),
        (Method::PATCH, "/api/v1/books/880001/reads/1"),
        (Method::DELETE, "/api/v1/books/880001/reads/1"),
        (Method::POST, "/api/v1/books/sync"),
        (Method::POST, "/api/reading/entries"),
        (Method::PATCH, "/api/reading/entries/1"),
        (Method::DELETE, "/api/reading/entries/1"),
        (Method::POST, "/api/reading/entries/1/sessions"),
        (Method::PATCH, "/api/reading/sessions/1"),
        (Method::DELETE, "/api/reading/sessions/1"),
    ] {
        let name = format!("nobody {method} {url}");
        let request = client.request(method, format!("{URL}{url}"));
        answers
            .add(name, request.header("origin", ORIGIN).json(&json!({})))
            .await;
    }
    // The last one is asked for, and no worker takes it here.
    for person in [&friend, &stranger, &empty, &failed] {
        let request = person.send(Way::App, Method::POST, "books/sync", Value::Null);
        answers
            .add(format!("{} POST /api/v1/books/sync", person.id), request)
            .await;
    }
    rows(&mut answers, &setup, &failed).await;
    sqlx::query("SELECT books_test.leave()")
        .execute(&setup.auth)
        .await
        .unwrap();
    answers.compare("books", include_str!("books_answers.json"));
}
