//! Every answer about films and shows, whole: the shelf, the diary, the statistics and the
//! changes of them, on the website and in the app. An account with a full shelf asks, then a
//! friend, a stranger, one that is blocked, one with nothing, and somebody without a sign-in.
//! Also what the dashboards, the charts and the feed show of it. The changes of the website are
//! those of another account with the same shelf, because nobody may send more than 120 a minute.
//!
//! TMDB has no key here. What needs it is in `tests/connections/films.rs`, and the tools of an
//! assistant are in `watching_tools_answers.rs`.
use super::{super::ORIGIN, Answers, Setup, URL, Write};
use crate::{
    direct_reads::trap,
    direct_sharing::{Person, Way},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike, Utc, Weekday};
use regex::{Captures, Regex};
use reqwest::Method;
use serde_json::{Value, json};
use std::sync::{LazyLock, OnceLock};

/// The numbers of the two people with a full shelf, as they are in their ids.
const OWNER: u8 = 1;
const WEB: u8 = 5;
/// The newest row of the fixture, and how many hours the owner is ahead of UTC.
static CLOCK: OnceLock<(NaiveDateTime, i64)> = OnceLock::new();

/// An id of the fixture: a title (`fa0`), a season (`fb0`), an episode (`fc0`), or a log
/// (`fd`), an entry (`fe`) or a play (`ff`) with the number of its person.
fn id(kind: &str, number: u32) -> String {
    format!("{kind}00000-0000-4000-8000-{number:012}")
}
/// Put the id for a name such as `TITLE7`, `ENTRY7` or `LOG7`. The last two are of the person
/// with this number.
pub(super) fn fill_of(person: u8, text: &str) -> String {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(TITLE|EPISODE|ENTRY|LOG)(\d+)").unwrap());
    let put = |found: &Captures| {
        let kind = match &found[1] {
            "TITLE" => "fa0",
            "EPISODE" => "fc0",
            "ENTRY" => &format!("fe{person}"),
            _ => &format!("fd{person}"),
        };
        id(kind, found[2].parse().unwrap())
    };
    NAME.replace_all(text, put).into_owned()
}
/// The `Idempotency-Key` with this number. The name of a request shows its last digit.
fn key(number: u32) -> String {
    format!(
        "f{:x}000000-0000-4000-8000-00000000000{:x}",
        number / 16,
        number % 16
    )
}
/// Every id that an answer shows as it is. The database makes up every other.
pub(super) fn known() -> &'static str {
    let titles = (0..40).map(|n| id("fa0", n));
    let seasons = (200..300).map(|n| id("fb0", n));
    let episodes = (2100..2900).map(|n| id("fc0", n));
    let owned = (1..=7).flat_map(|person| {
        let of = move |kind: &str, n| id(&format!("{kind}{person}"), n);
        (0..40).flat_map(move |n| [of("fd", n), of("fe", n)])
    });
    let keys = (0..160).map(key);
    let all = titles
        .chain(seasons)
        .chain(episodes)
        .chain(owned)
        .chain(keys);
    String::leak(all.collect::<Vec<_>>().join(" ") + NEW_LOGS[0] + NEW_LOGS[1])
}
/// Of the diary of the app, which makes the ids itself.
const NEW_LOGS: [&str; 2] = [
    " fd000000-0000-4000-8000-000000000001",
    " fd000000-0000-4000-8000-000000000002",
];

const SHELF: &[(Way, &str)] = &[
    (Way::Web, "watching/entries"),
    (Way::Web, "watching/entries?kind=movie&status=watched"),
    (Way::Web, "watching/entries?kind=tv&status="),
    (Way::Web, "watching/entries?kind=tv&status=watched"),
    (Way::Web, "watching/entries?kind=book&status=read"),
    (Way::Web, "watching/entries/ENTRY1"),
    (Way::Web, "watching/entries/ENTRY22"),
    (Way::Web, "watching/entries/ENTRY11"),
    (Way::Web, "watching/entries/1"),
    (Way::Web, "watching/entries/ENTRY21/episodes"),
    (Way::Web, "watching/entries/ENTRY22/episodes"),
    (Way::Web, "watching/entries/ENTRY24/episodes"),
    (Way::Web, "watching/entries/ENTRY1/episodes"),
    (Way::Web, "watching/titles/TITLE1"),
    (Way::Web, "watching/titles/TITLE4"),
    (Way::Web, "watching/titles/TITLE22"),
    (Way::Web, "watching/titles/TITLE99"),
    (Way::Web, "watching/titles/1"),
    (Way::App, "watching/titles"),
    (Way::App, "watching/titles?kind=tv&status=watching,paused"),
    (Way::App, "watching/titles?isFavorite=true&limit=2"),
    (
        Way::App,
        "watching/titles?status=watched,read&kind=book&sort=year&limit=0&isFavorite=false&cursor=x",
    ),
    (Way::App, "watching/titles/TITLE1"),
    (Way::App, "watching/titles/TITLE3"),
    (Way::App, "watching/titles/TITLE4"),
    (Way::App, "watching/titles/TITLE11"),
    (Way::App, "watching/titles/TITLE21"),
    (Way::App, "watching/titles/TITLE22"),
    (Way::App, "watching/titles/TITLE26"),
    (Way::App, "watching/titles/TITLE99"),
    (Way::App, "watching/titles/1"),
    (Way::App, "watching/titles/TITLE21/seasons/1"),
    (Way::App, "watching/titles/TITLE22/seasons/0"),
    (Way::App, "watching/titles/TITLE22/seasons/1"),
    (Way::App, "watching/titles/TITLE22/seasons/2"),
    (Way::App, "watching/titles/TITLE22/seasons/01"),
    (Way::App, "watching/titles/TITLE1/seasons/1"),
    (Way::App, "watching/top-picks"),
];
/// Without TMDB these have no answer, or only an old one. A person may ask it 20 times a
/// minute.
const LOOKUPS: &[(Way, &str)] = &[
    (Way::App, "watching/titles/TITLE2"),
    (Way::App, "watching/titles/TITLE9"),
    (Way::App, "watching/titles/TITLE24/seasons/1"),
    (Way::App, "watching/titles/TITLE28"),
    (Way::App, "watching/search?q=harbour&kind=movie"),
    (Way::App, "watching/search?q=nothing%20like%20it"),
    (Way::App, "watching/search?q=%20"),
    (Way::App, "watching/search?q=harbour&kind=book"),
    (Way::App, "watching/search?q=harbour&year=99"),
    (Way::Web, "watching/titles/TITLE25"),
    (Way::Web, "watching/titles/TITLE9"),
    (Way::Web, "watching/search?q=kelp"),
    (Way::Web, "watching/search?q=nothing%20like%20it"),
    (Way::Web, "watching/search?q=%20"),
    (Way::Web, "watching/search?q=kelp&kind=book"),
];
const DIARY: &[(Way, &str)] = &[
    (Way::Web, "watching/diary"),
    (Way::Web, "watching/diary?from=2024-03-01&to=2024-03-04"),
    (Way::Web, "watching/diary?from=2024-03-02&to=2024-03-01"),
    (Way::Web, "watching/diary?from=2024-3-1&to=2024-02-30"),
    (Way::App, "watching/diary"),
    (
        Way::App,
        "watching/diary?kind=tv&from=2024-02-01&to=2024-03-01",
    ),
    (
        Way::App,
        "watching/diary?kind=book&from=2024-02-30&to=x&sort=day&limit=101&cursor=x",
    ),
    (Way::App, "watching/diary?from=2024-03-02&to=2024-03-01"),
    (Way::App, "watching/diary/LOG1"),
    (Way::App, "watching/diary/LOG9"),
    (Way::App, "watching/diary/LOG12"),
    (Way::App, "watching/diary/LOG13"),
    (Way::App, "watching/diary/1"),
];
const NUMBERS: &[(Way, &str)] = &[
    (Way::App, "watching/counts"),
    (Way::App, "watching/stats"),
    (Way::App, "watching/stats?year=2024"),
    (Way::App, "watching/stats?year=24"),
    (Way::App, "watching/statistics"),
    (
        Way::App,
        "watching/statistics?interval=month&from=2023-12-31&to=2024-03-05",
    ),
    (
        Way::App,
        "watching/statistics?interval=day&from=2024-03-01&to=2024-03-05",
    ),
    (
        Way::App,
        "watching/statistics?interval=year&from=2022-01-01&to=2024-12-31",
    ),
    (
        Way::App,
        "watching/statistics?interval=hour&from=2024-3-4&to=never",
    ),
    (Way::Web, "watching/stats"),
    (Way::Web, "watching/stats?year=2023"),
    (Way::Web, "watching/stats?year=2024"),
    (Way::Web, "watching/stats?year=0.5"),
    (Way::Web, "watching/stats?year=never"),
    (Way::Web, "watching/sharing"),
    (
        Way::Web,
        "analytics/areas?area=watching&from=2023-12-31T00:00:00Z&to=2024-03-05T23:59:59Z&granularity=month&tz=UTC",
    ),
    (
        Way::Web,
        "analytics/areas?area=watching&from=2024-01-09T00:00:00Z&to=2024-03-02T23:59:59Z&granularity=week&fill=data&tz=UTC",
    ),
];
const SHOWN: &[(Way, &str)] = &[
    (Way::App, "home/media"),
    (Way::Web, "dashboard/media"),
    (Way::App, "settings"),
];
/// Updates of the owner, by what stands in the way of showing them.
const POSTS: [(&str, &str); 7] = [
    ("watch-log:LOG1", "for friends"),
    ("watch-log:LOG4", "imported"),
    ("watch-log:LOG5", "private"),
    ("watch-log:LOG11", "hidden by an admin"),
    ("watch-log:LOG12", "removed from the shelf"),
    ("watch-episodes:ENTRY21:2024-02-11", "two episodes of a day"),
    ("watch-episodes:ENTRY28:2023-12-31", "for everybody"),
];

/// A time of the clock. The others are whole minutes from the newest, and `Answers` names them.
fn moment(text: &str) -> Option<&'static str> {
    let at: NaiveDateTime = text.trim_end_matches('Z').replace(' ', "T").parse().ok()?;
    ((Utc::now().naive_utc() - at).abs() < Duration::minutes(20)).then_some("<now>")
}
/// A time of a row, which has no zone and can have a microsecond. A fixed one is longer ago.
fn stored(text: &str) -> Option<String> {
    let at: NaiveDateTime = text.replace(' ', "T").parse().ok()?;
    let (newest, _) = CLOCK.get().unwrap();
    let distance = at - *newest;
    let whole = distance == Duration::minutes(distance.num_minutes());
    (whole && distance.num_days().abs() < 90)
        .then(|| format!("<newest {:+} min>", distance.num_minutes()))
}
/// Today is another day for the owner than for the others, who have no zone.
fn day(text: &str) -> Option<&'static str> {
    let (_, hours) = CLOCK.get().unwrap();
    let now = Utc::now().naive_utc();
    let is = |at: NaiveDateTime| at.date().to_string() == text;
    if is(now) {
        Some("<today>")
    } else if is(now + Duration::hours(*hours)) {
        Some("<today where the owner lives>")
    } else {
        None
    }
}
pub(super) fn named(value: &mut Value) {
    static DAY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d{4}-\d\d-\d\d([T ]\d\d:\d\d:\d\d(\.\d+)?Z?)?").unwrap());
    match value {
        Value::String(text) => {
            let named = DAY.replace_all(text, |found: &Captures| {
                let all = &found[0];
                let name = if found.get(1).is_none() {
                    day(all).map(str::to_owned)
                } else if let Some(now) = moment(all) {
                    Some(now.to_owned())
                } else {
                    stored(all)
                };
                name.unwrap_or_else(|| all.to_owned())
            });
            *text = named.into_owned();
        }
        Value::Array(items) => items.iter_mut().for_each(named),
        Value::Object(fields) => {
            // What has no day of its own has the one it was written down on.
            let posted = fields.get("postedAt").and_then(Value::as_str);
            let posted = posted.and_then(|at| at.get(..10)).map(str::to_owned);
            if let Some(posted) = posted
                && fields.get("day").is_some_and(|day| *day == posted)
            {
                fields.insert("day".into(), json!("<the day of postedAt>"));
            }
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
fn prepare(body: &mut Value) {
    if let Some(all) = body.as_object_mut() {
        if all.contains_key("watching") && all.contains_key("books") {
            // Of a dashboard only this is about films and shows.
            let watching = all["watching"].take();
            *all = json!({"watching":watching}).as_object().unwrap().clone();
        }
        if let Some(privacy) = all.get_mut("privacy") {
            // And of the settings only who sees the shelf, and how many titles each may see.
            let watching = privacy["moviesAndTv"].take();
            *all = json!({"moviesAndTv":watching}).as_object().unwrap().clone();
        }
        // Every week since the first day, up to today. Only those with a film or an episode
        // stay the same.
        let to = all.get("to").and_then(Value::as_str);
        let today = to.filter(|to| day(to).is_some()).map(str::to_owned);
        if let (Some(today), Some(Value::Array(points))) = (today, all.get_mut("series")) {
            let today: NaiveDate = today.parse().unwrap();
            let week = today.week(Weekday::Mon).first_day().to_string();
            points.retain(|point| point["movieCount"] != 0 || point["episodeCount"] != 0);
            for point in points.iter_mut().filter(|point| point["date"] == week) {
                point["date"] = json!("<this week>");
            }
        }
        let (now, (_, hours)) = (Utc::now().naive_utc(), CLOCK.get().unwrap());
        let years = [now, now + Duration::hours(*hours)].map(|at| json!(at.year()));
        if all.get("year").is_some_and(|year| years.contains(year)) {
            all.insert("year".into(), json!("<this year>"));
        }
    }
    named(body);
}
/// A change of several titles gives them one time, and the website sorts by nothing else. An
/// entry that is not of the fixture has another id in each run, and its title does not.
fn prepare_picks(body: &mut Value) {
    if let Some(Value::Array(entries)) = body.get_mut("entries") {
        entries.sort_by_key(|entry| entry["title"]["id"].to_string());
    }
    prepare(body);
}

/// A list of changes, each with its names filled in. An empty body means none.
fn changes(way: Way, person: u8, all: Vec<(Option<u32>, Method, &str, Value)>) -> Vec<Write> {
    let of = |(number, method, path, sent): (Option<u32>, Method, &str, Value)| {
        let path = &*fill_of(person, &format!("watching/{path}")).leak();
        let key = number.map(|number| &*key(number).leak());
        let sent = serde_json::from_str(&fill_of(person, &sent.to_string())).unwrap();
        (way, method, path, key, sent)
    };
    all.into_iter().map(of).collect()
}

/// The changes of the app. A refusal leaves its key free for the next try.
fn app_shelf() -> Vec<Write> {
    use Method as M;
    let add = |number, sent| (Some(number), M::POST, "titles", sent);
    let status = |number, path, sent| (Some(number), M::PUT, path, sent);
    let edit = |number, path, sent| (Some(number), M::PATCH, path, sent);
    let marks = |number, path, sent| (Some(number), M::POST, path, sent);
    let rate = |number, path, sent| (Some(number), M::PUT, path, sent);
    let picks = |number, kind, sent| (Some(number), M::PUT, kind, sent);
    let remove = |number, path| (Some(number), M::DELETE, path, Value::Null);
    let waits = json!({"kind":"movie","tmdbId":870_008,"status":"watchlist"});
    let one = |episode: u8, day: &str| json!({"scope":"episode","seasonNumber":1,"episodeNumber":episode,"isWatched":true,"watchedOn":day});
    changes(
        Way::App,
        OWNER,
        vec![
            // A title that nobody has. A key belongs to one request.
            (None, M::POST, "titles", waits.clone()),
            add(1, waits.clone()),
            add(1, waits),
            add(
                1,
                json!({"kind":"movie","tmdbId":870_008,"status":"watched"}),
            ),
            add(
                2,
                json!({"kind":"movie","tmdbId":870_008,"status":"watched"}),
            ),
            add(
                3,
                json!({"kind":"movie","tmdbId":870_008,"status":"dropped"}),
            ),
            add(
                3,
                json!({"kind":"movie","tmdbId":870_999,"status":"watched"}),
            ),
            add(3, json!({"tmdbId":870_027,"status":"watching"})),
            add(3, json!({"kind":"tv","tmdbId":870_027,"status":"watching"})),
            // One that was removed gets a new entry.
            add(
                4,
                json!({"kind":"movie","tmdbId":870_011,"status":"watchlist"}),
            ),
            status(5, "titles/TITLE3/status", json!({"status":"watchlist"})),
            status(5, "titles/TITLE3/status", json!({"status":"watchlist"})),
            status(6, "titles/TITLE23/status", json!({"status":"watched"})),
            status(
                6,
                "titles/TITLE23/status",
                json!({"status":"watching","version":9}),
            ),
            status(
                6,
                "titles/TITLE23/status",
                json!({"status":"watching","version":1}),
            ),
            status(7, "titles/TITLE99/status", json!({"status":"watching"})),
            status(7, "titles/1/status", json!({"status":"watching"})),
            status(7, "titles/TITLE1/status", json!({})),
            edit(7, "titles/TITLE7", json!({"rating":3})),
            edit(
                7,
                "titles/TITLE1",
                json!({"rating":4.5,"isFavorite":false,"visibility":"private","version":3}),
            ),
            edit(
                7,
                "titles/TITLE1",
                json!({"rating":4.5,"isFavorite":false,"visibility":"private","version":3}),
            ),
            edit(8, "titles/TITLE1", json!({"rating":4,"version":3})),
            edit(8, "titles/TITLE1", json!({"rating":4.2})),
            edit(8, "titles/TITLE1", json!({"visibility":"followers"})),
            edit(8, "titles/TITLE1", json!({})),
            edit(
                8,
                "titles/TITLE1",
                json!({"rating":null,"visibility":"friends"}),
            ),
            edit(9, "titles/TITLE10", json!({"visibility":"public"})),
            // A film that waits has been watched once it has a rating.
            edit(
                9,
                "titles/TITLE8",
                json!({"rating":0.5,"visibility":"public"}),
            ),
            // Episodes: one without a day, all up to one, one that is far away, and all again.
            marks(10, "titles/TITLE22/episode-marks", one(2, "2024-04-02")),
            marks(10, "titles/TITLE22/episode-marks", one(2, "2024-04-02")),
            marks(11, "titles/TITLE22/episode-marks", one(4, "2024-04-02")),
            marks(11, "titles/TITLE22/episode-marks", one(9, "2024-04-02")),
            marks(
                11,
                "titles/TITLE22/episode-marks",
                json!({"scope":"season","seasonNumber":7,"isWatched":true,"watchedOn":null}),
            ),
            marks(
                11,
                "titles/TITLE22/episode-marks",
                json!({"scope":"up_to","seasonNumber":1,"episodeNumber":3,"isWatched":true,"watchedOn":null}),
            ),
            marks(
                12,
                "titles/TITLE22/episode-marks",
                json!({"scope":"season","seasonNumber":1,"isWatched":false,"version":1}),
            ),
            marks(
                12,
                "titles/TITLE22/episode-marks",
                json!({"scope":"season","seasonNumber":1,"isWatched":false}),
            ),
            marks(
                13,
                "titles/TITLE22/episode-marks",
                json!({"scope":"season","seasonNumber":1,"isWatched":true}),
            ),
            marks(
                13,
                "titles/TITLE22/episode-marks",
                json!({"scope":"season","seasonNumber":1,"episodeNumber":1,"isWatched":false}),
            ),
            marks(13, "titles/TITLE1/episode-marks", one(1, "2024-04-02")),
            marks(13, "titles/TITLE24/episode-marks", one(1, "2024-04-02")),
            // The last episodes of a show that is over.
            marks(
                13,
                "titles/TITLE27/episode-marks",
                json!({"scope":"season","seasonNumber":1,"isWatched":true,"watchedOn":"2024-04-03"}),
            ),
            rate(14, "titles/TITLE27/seasons/1/rating", json!({"rating":3.5})),
            rate(14, "titles/TITLE27/seasons/1/rating", json!({"rating":3.5})),
            rate(
                15,
                "titles/TITLE27/seasons/1/rating",
                json!({"rating":2,"ratingVersion":9}),
            ),
            rate(
                15,
                "titles/TITLE27/seasons/1/rating",
                json!({"rating":null,"ratingVersion":1}),
            ),
            rate(16, "titles/TITLE27/seasons/2/rating", json!({"rating":2})),
            rate(16, "titles/TITLE27/seasons/01/rating", json!({"rating":2})),
            rate(16, "titles/TITLE27/seasons/1/rating", json!({"rating":6})),
            rate(16, "titles/TITLE1/seasons/1/rating", json!({"rating":2})),
            rate(16, "titles/TITLE26/seasons/1/rating", json!({"rating":2})),
            // Top picks: in order, twice, of the other kind, too many, and none.
            picks(
                17,
                "top-picks/movie",
                json!({"titleIds":["TITLE8","TITLE1"]}),
            ),
            picks(
                17,
                "top-picks/movie",
                json!({"titleIds":["TITLE8","TITLE1"]}),
            ),
            picks(
                18,
                "top-picks/movie",
                json!({"titleIds":["TITLE8","TITLE8"]}),
            ),
            picks(18, "top-picks/movie", json!({"titleIds":["TITLE27"]})),
            picks(
                18,
                "top-picks/movie",
                json!({"titleIds":["TITLE1","TITLE2","TITLE3","TITLE4","TITLE5"]}),
            ),
            picks(18, "top-picks/book", json!({"titleIds":[]})),
            picks(18, "top-picks/tv", json!({"titleIds":[]})),
            remove(19, "titles/TITLE5?version=9"),
            remove(19, "titles/TITLE5?version=01"),
            remove(19, "titles/TITLE5?version=2"),
            remove(19, "titles/TITLE5?version=2"),
            remove(20, "titles/TITLE5"),
            remove(21, "titles/TITLE8"),
        ],
    )
}
/// The diary of the app. The ids are new, and an id can belong to only one person.
fn app_diary() -> Vec<Write> {
    use Method as M;
    let [first, second] = NEW_LOGS.map(str::trim);
    let log = |number, sent| (Some(number), M::POST, "diary", sent);
    let edit = |number, path, sent| (Some(number), M::PATCH, path, sent);
    let remove = |number, path| (Some(number), M::DELETE, path, Value::Null);
    let film = json!({"id":first,"titleId":"TITLE1","watchedOn":"2024-05-01","rating":4,"isRewatch":true,
        "review":" Seen again ","tags":[" ice ","sea"],"isFavorite":true});
    let season = json!({"id":second,"titleId":"TITLE21","seasonNumber":2,"watchedOn":null});
    changes(
        Way::App,
        OWNER,
        vec![
            log(30, film.clone()),
            log(30, film.clone()),
            log(31, film),
            log(
                31,
                json!({"id":second,"titleId":"TITLE1","seasonNumber":1,"watchedOn":null}),
            ),
            log(
                31,
                json!({"id":second,"titleId":"TITLE21","watchedOn":null,"titleVersion":9}),
            ),
            log(
                31,
                json!({"id":second,"titleId":"TITLE99","watchedOn":null}),
            ),
            log(31, json!({"id":second,"titleId":"TITLE21"})),
            log(31, json!({"id":"1","titleId":"TITLE21","watchedOn":null})),
            log(31, season),
            edit(
                32,
                "diary/LOG1",
                json!({"rating":2,"review":null,"tags":[],"version":1}),
            ),
            edit(
                32,
                "diary/LOG1",
                json!({"rating":2,"review":null,"tags":[],"version":1}),
            ),
            edit(33, "diary/LOG1", json!({"rating":1,"version":1})),
            edit(33, "diary/LOG1", json!({"watchedOn":"2024-02-30"})),
            edit(33, "diary/LOG1", json!({})),
            edit(33, "diary/LOG2", json!({"seasonNumber":1})),
            // About the whole show now, and then about a season that it does not have.
            edit(33, "diary/LOG9", json!({"seasonNumber":null})),
            edit(
                34,
                "diary/LOG9",
                json!({"seasonNumber":7,"isRewatch":true,"version":4}),
            ),
            edit(35, "diary/LOG9", json!({"seasonNumber":1,"version":4})),
            edit(35, "diary/LOG12", json!({"rating":1})),
            edit(35, "diary/LOG12", json!({"rating":1,"version":1})),
            remove(36, "diary/LOG6?version=9"),
            remove(36, "diary/LOG6?version=x"),
            remove(36, "diary/LOG6?version=1"),
            remove(36, "diary/LOG6?version=1"),
            remove(37, "diary/LOG6"),
            remove(37, "diary/1"),
        ],
    )
}

/// The changes of the website. They have no key, so the same one twice is two changes.
fn web_shelf() -> Vec<Write> {
    use Method as M;
    let add = |sent| (None, M::POST, "entries", sent);
    let edit = |path, sent| (None, M::PATCH, path, sent);
    let marks = |path, sent| (None, M::POST, path, sent);
    let rate = |path, sent| (None, M::PUT, path, sent);
    let remove = |path| (None, M::DELETE, path, Value::Null);
    changes(
        Way::Web,
        WEB,
        vec![
            add(json!({"titleId":"TITLE8"})),
            add(json!({"titleId":"TITLE8","status":"watched"})),
            add(json!({"titleId":"TITLE8","status":"dropped"})),
            add(json!({"titleId":"TITLE26","status":"watched"})),
            add(json!({"kind":"tv","tmdbId":870_026,"status":"paused"})),
            add(json!({"kind":"tv","tmdbId":870_999})),
            add(json!({"titleId":"TITLE99"})),
            add(json!({"titleId":"TITLE8","kind":"movie","tmdbId":870_008})),
            add(json!({"titleId":"TITLE8","status":"read"})),
            edit(
                "entries/ENTRY6",
                json!({"rating":7,"liked":true,"visibility":"public","expectedVersion":2}),
            ),
            edit("entries/ENTRY6", json!({"rating":1,"expectedVersion":2})),
            edit("entries/ENTRY6", json!({"rating":11})),
            edit("entries/ENTRY6", json!({"status":"dropped"})),
            edit(
                "entries/ENTRY6",
                json!({"status":"watchlist","rating":null}),
            ),
            edit("entries/ENTRY6", json!({})),
            edit("entries/ENTRY2", json!({"liked":true})),
            edit("entries/ENTRY2", json!({"favouritePosition":4})),
            edit("entries/ENTRY9", json!({"favouritePosition":4})),
            edit("entries/ENTRY2", json!({"favouritePosition":null})),
            edit("entries/ENTRY10", json!({"visibility":"followers"})),
            edit("entries/ENTRY11", json!({"rating":1})),
            edit("entries/1", json!({"rating":1})),
            marks(
                "entries/ENTRY22/episodes",
                json!({"watched":true,"seasonNumber":1,"episodeNumber":2}),
            ),
            marks(
                "entries/ENTRY22/episodes",
                json!({"watched":true,"upTo":{"seasonNumber":1,"episodeNumber":3},"watchedOn":"2024-06-01"}),
            ),
            marks(
                "entries/ENTRY22/episodes",
                json!({"watched":true,"episodeId":"EPISODE2214"}),
            ),
            marks(
                "entries/ENTRY22/episodes",
                json!({"watched":true,"episodeId":"EPISODE2201","watchedOn":null}),
            ),
            marks(
                "entries/ENTRY22/episodes",
                json!({"watched":false,"seasonNumber":1,"expectedVersion":1}),
            ),
            marks(
                "entries/ENTRY22/episodes",
                json!({"watched":false,"seasonNumber":1}),
            ),
            marks(
                "entries/ENTRY22/episodes",
                json!({"watched":true,"seasonNumber":1,"episodeNumber":9}),
            ),
            marks(
                "entries/ENTRY22/episodes",
                json!({"watched":true,"seasonNumber":1,"episodeId":"EPISODE2211"}),
            ),
            marks(
                "entries/ENTRY1/episodes",
                json!({"watched":true,"seasonNumber":1}),
            ),
            marks(
                "entries/ENTRY24/episodes",
                json!({"watched":true,"seasonNumber":1}),
            ),
            // A show that is over goes on again, and ends again.
            marks(
                "entries/ENTRY21/episodes",
                json!({"watched":false,"seasonNumber":2,"episodeNumber":2}),
            ),
            marks(
                "entries/ENTRY21/episodes",
                json!({"watched":true,"upTo":{"seasonNumber":2,"episodeNumber":2},"watchedOn":"2024-06-02"}),
            ),
            rate(
                "entries/ENTRY21/seasons/1/rating",
                json!({"rating":4,"expectedVersion":1}),
            ),
            rate(
                "entries/ENTRY21/seasons/1/rating",
                json!({"rating":5,"expectedVersion":1}),
            ),
            rate("entries/ENTRY21/seasons/1/rating", json!({"rating":null})),
            rate("entries/ENTRY21/seasons/7/rating", json!({"rating":5})),
            rate("entries/ENTRY21/seasons/one/rating", json!({"rating":5})),
            rate("entries/ENTRY21/seasons/1/rating", json!({})),
            rate("entries/ENTRY1/seasons/1/rating", json!({"rating":5})),
            remove("entries/ENTRY3?version=9"),
            remove("entries/ENTRY3?version=x"),
            remove("entries/ENTRY3"),
            remove("entries/ENTRY3"),
        ],
    )
}
fn web_diary() -> Vec<Write> {
    use Method as M;
    let log = |sent| (None, M::POST, "logs", sent);
    let on = |path, sent| (None, M::POST, path, sent);
    let edit = |path, sent| (None, M::PATCH, path, sent);
    let remove = |path| (None, M::DELETE, path, Value::Null);
    let imported = json!({"titleId":"TITLE7","watchedOn":"2024-07-02","externalId":"letterboxd-2","importSource":"letterboxd"});
    let mut again = imported.clone();
    again["rating"] = json!(3);
    changes(
        Way::Web,
        WEB,
        vec![
            log(
                json!({"titleId":"TITLE7","watchedOn":"2024-07-01","rating":8,"review":" From the website ","tags":[" a "],"liked":true}),
            ),
            // Without a day it is today, where the person lives.
            log(json!({"titleId":"TITLE7"})),
            log(imported),
            log(again),
            log(json!({"titleId":"TITLE8","externalId":"letterboxd-2"})),
            log(json!({"titleId":"TITLE7","target":"show"})),
            log(json!({"titleId":"TITLE7","expectedVersion":9})),
            log(json!({"titleId":"TITLE7","rating":11})),
            log(json!({"titleId":"TITLE99"})),
            log(json!({"titleId":"TITLE28","target":"season","seasonNumber":1,"watchedOn":null})),
            log(json!({"titleId":"TITLE28","target":"season"})),
            on(
                "entries/ENTRY21/logs",
                json!({"watchedOn":"2024-07-03","target":"show","rating":9}),
            ),
            on("entries/ENTRY21/logs", json!({"watchedOn":"2024-07-04"})),
            on("entries/ENTRY99/logs", json!({"watchedOn":"2024-07-04"})),
            edit(
                "logs/LOG5",
                json!({"rating":null,"review":"","tags":["x"],"watchedOn":null,"expectedVersion":1}),
            ),
            edit("logs/LOG5", json!({"rating":1,"expectedVersion":1})),
            edit("logs/LOG5", json!({"target":"season","seasonNumber":1})),
            edit("logs/LOG5", json!({})),
            edit("logs/LOG8", json!({"target":"season","seasonNumber":2})),
            edit("logs/LOG12", json!({"rating":1})),
            edit("logs/1", json!({"rating":1})),
            remove("logs/LOG7?version=9"),
            remove("logs/LOG7?version=1"),
            remove("logs/LOG7"),
        ],
    )
}
fn web_settings() -> Vec<Write> {
    let put = |path, sent| (None, Method::PUT, path, sent);
    changes(
        Way::Web,
        WEB,
        vec![
            put(
                "favourites",
                json!({"kind":"tv","entryIds":["ENTRY22","ENTRY21"]}),
            ),
            put("favourites", json!({"kind":"tv","entryIds":["ENTRY1"]})),
            put(
                "favourites",
                json!({"kind":"tv","entryIds":["ENTRY22","ENTRY22"]}),
            ),
            put("favourites", json!({"kind":"book","entryIds":[]})),
            put("favourites", json!({"kind":"movie","entryIds":[]})),
            put("sharing", json!({"defaultVisibility":"friends"})),
            put("sharing", json!({"defaultVisibility":"followers"})),
            put(
                "sharing",
                json!({"defaultVisibility":"public","applyToShelf":true}),
            ),
        ],
    )
}

/// Everybody asks. Who has no sign-in asks each route once, at the end.
async fn reads(answers: &mut Answers<'_>, people: &[&Person<'_>], reads: &[(Way, &str)]) {
    for &(way, path) in reads {
        for person in people {
            let name = format!("{} GET {}", person.id, Answers::url(way, path));
            let request = person.get(way, &fill_of(OWNER, path));
            answers.add(name, request).await;
        }
    }
}

/// The order of a list, page by page. What a title or a log shows is in the first list.
async fn order(answers: &mut Answers<'_>, person: &Person<'_>, path: &str) {
    let (mut more, mut pages) = (String::new(), vec![]);
    loop {
        let page = person.get(Way::App, &format!("{path}{more}"));
        let mut page: Value = page.send().await.unwrap().json().await.unwrap();
        let next = page["nextCursor"].as_str().map(str::to_owned);
        named(&mut page);
        let rows = page["items"].as_array().unwrap();
        let rows: Vec<_> = rows.iter().map(|row| &row["id"]).collect();
        pages.push(json!({"items":rows,"nextCursor":page["nextCursor"]}));
        let Some(next) = next else { break };
        more = format!("&cursor={next}");
        assert!(pages.len() < 9, "{path} does not end");
    }
    let mut pages = json!(pages);
    answers.names.replace(&mut pages);
    answers
        .found
        .push(json!({"order for":person.id,"request":format!("GET /api/v1/{path}"),"pages":pages}));
}

/// Keep what a change writes, which no answer shows.
pub(super) async fn rows(answers: &mut Answers<'_>, setup: &Setup, people: &[&Person<'_>]) {
    for person in people {
        let mut rows: Value = sqlx::query_scalar("SELECT watching_test.rows($1)")
            .bind(person.id)
            .fetch_one(&setup.auth)
            .await
            .unwrap();
        named(&mut rows);
        answers.names.replace(&mut rows);
        answers.found.push(json!({"rows of":person.id,"rows":rows}));
    }
}

/// What others see of the owner in the feed. Its own test stores no film. Here the answer
/// depends on whom an entry is for, which the changes of a shelf decide.
async fn shown(answers: &mut Answers<'_>, viewers: &[&Person<'_>]) {
    for viewer in viewers {
        let path = "feed?timeZone=UTC&limit=50";
        let name = format!("{} GET /api/v1/{path}", viewer.id);
        answers.add(name, viewer.get(Way::App, path)).await;
        for (post, why) in POSTS {
            let path = format!("posts/{}/comments", fill_of(OWNER, post));
            let name = format!("{} GET /api/v1/{path} ({why})", viewer.id);
            answers.add(name, viewer.get(Way::App, &path)).await;
        }
    }
}

async fn images(setup: &Setup, days: Option<i32>) {
    sqlx::query("SELECT watching_test.images($1)")
        .bind(days)
        .execute(&setup.auth)
        .await
        .unwrap();
}

/// A server whose requests to TMDB go to this address, and the newest row.
pub(super) async fn start(proxy: &str) -> (Setup, NaiveDateTime) {
    // A day ends somewhere at every full hour, and no day may end in between.
    while Utc::now().minute() >= 57 {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    let setup = Setup::behind(proxy).await;
    let (newest, hours): (NaiveDateTime, i32) =
        sqlx::query_as("SELECT * FROM watching_test.clock()")
            .fetch_one(&setup.auth)
            .await
            .unwrap();
    CLOCK.set((newest, hours.into())).unwrap();
    images(&setup, Some(0)).await;
    (setup, newest)
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let (proxy, asked) = trap().await;
    let (setup, newest) = start(&proxy).await;
    let client = &setup.client;
    let owner = Person::sign_in(client, &setup.auth, "watch-owner", 1).await;
    let friend = Person::sign_in(client, &setup.auth, "watch-friend", 2).await;
    let blocked = Person::sign_in(client, &setup.auth, "watch-blocked", 3).await;
    let stranger = Person::sign_in(client, &setup.auth, "watch-stranger", 4).await;
    let empty = Person::sign_in(client, &setup.auth, "watch-empty", 5).await;
    let web = Person::sign_in(client, &setup.auth, "watch-web", 6).await;
    let all = [&owner, &friend, &empty];
    let in_the_app = [&owner, &friend];
    let on_the_website = [&web, &stranger];
    let only_empty = [&empty];

    let mut answers = Answers::new(client, &in_the_app, newest.and_utc(), known(), prepare);
    for all_of_them in [SHELF, DIARY, NUMBERS, SHOWN] {
        reads(&mut answers, &all, all_of_them).await;
    }
    for sort in ["updated", "watched", "rating", "title"] {
        order(
            &mut answers,
            &owner,
            &format!("watching/titles?sort={sort}&limit=5"),
        )
        .await;
    }
    for sort in ["watched", "rating", "title"] {
        order(
            &mut answers,
            &owner,
            &format!("watching/diary?sort={sort}&limit=5"),
        )
        .await;
    }
    reads(&mut answers, &[&owner, &empty], LOOKUPS).await;
    shown(&mut answers, &[&friend, &blocked, &stranger]).await;
    rows(&mut answers, &setup, &[&owner, &empty]).await;

    for changes in [app_shelf(), app_diary()] {
        answers.writes(&changes).await;
    }
    rows(&mut answers, &setup, &in_the_app).await;
    answers.people = &on_the_website;
    for changes in [web_shelf(), web_diary()] {
        answers.writes(&changes).await;
    }
    answers.prepare = prepare_picks;
    answers.writes(&web_settings()).await;
    answers.prepare = prepare;
    reads(&mut answers, &[&web], &[(Way::App, "settings")]).await;
    rows(&mut answers, &setup, &on_the_website).await;
    // What the owner had for friends is private now, or the other way round.
    shown(&mut answers, &[&friend]).await;

    // A shelf with a title, of which nothing has been watched yet.
    let waits = json!({"kind":"movie","tmdbId":870_008,"status":"watchlist"});
    let add = vec![(Some(1), Method::POST, "titles", waits)];
    answers.people = &only_empty;
    answers.writes(&changes(Way::App, OWNER, add)).await;
    reads(&mut answers, &[&empty], SHOWN).await;

    // The addresses of pictures, with sizes that are old, expired or not there.
    for (days, age) in [
        (Some(40), "old"),
        (Some(200), "expired"),
        (None, "not there"),
    ] {
        images(&setup, days).await;
        for (way, path) in [
            (Way::App, "watching/titles?sort=title&limit=1"),
            (Way::App, "watching/titles/TITLE1"),
            (Way::App, "watching/diary?sort=title&limit=1"),
            (Way::App, "home/media"),
            (Way::Web, "watching/entries?kind=movie&status=watched"),
            (Way::Web, "watching/titles/TITLE1"),
        ] {
            let name = format!(
                "{} GET {} (sizes {age})",
                blocked.id,
                Answers::url(way, path)
            );
            answers
                .add(name, blocked.get(way, &fill_of(OWNER, path)))
                .await;
        }
    }
    rows(&mut answers, &setup, &[&blocked]).await;

    for (method, path) in [
        (Method::GET, "v1/watching/titles"),
        (Method::GET, "v1/watching/titles/1"),
        (Method::GET, "v1/watching/titles/1/seasons/1"),
        (Method::GET, "v1/watching/top-picks"),
        (Method::GET, "v1/watching/search"),
        (Method::GET, "v1/watching/diary"),
        (Method::GET, "v1/watching/diary/1"),
        (Method::GET, "v1/watching/counts"),
        (Method::GET, "v1/watching/stats"),
        (Method::GET, "v1/watching/statistics"),
        (Method::GET, "watching/entries"),
        (Method::GET, "watching/entries/1"),
        (Method::GET, "watching/entries/1/episodes"),
        (Method::GET, "watching/titles/1"),
        (Method::GET, "watching/movies/1/credits"),
        (Method::GET, "watching/movies/1/credits/1"),
        (Method::GET, "watching/search"),
        (Method::GET, "watching/diary"),
        (Method::GET, "watching/stats"),
        (Method::GET, "watching/sharing"),
        (Method::POST, "v1/watching/titles"),
        (Method::PATCH, "v1/watching/titles/1"),
        (Method::DELETE, "v1/watching/titles/1"),
        (Method::PUT, "v1/watching/titles/1/status"),
        (Method::POST, "v1/watching/titles/1/episode-marks"),
        (Method::PUT, "v1/watching/titles/1/seasons/1/rating"),
        (Method::POST, "v1/watching/diary"),
        (Method::PATCH, "v1/watching/diary/1"),
        (Method::DELETE, "v1/watching/diary/1"),
        (Method::PUT, "v1/watching/top-picks/movie"),
        (Method::POST, "watching/entries"),
        (Method::PATCH, "watching/entries/1"),
        (Method::DELETE, "watching/entries/1"),
        (Method::POST, "watching/entries/1/episodes"),
        (Method::PUT, "watching/entries/1/seasons/1/rating"),
        (Method::POST, "watching/entries/1/logs"),
        (Method::POST, "watching/logs"),
        (Method::PATCH, "watching/logs/1"),
        (Method::DELETE, "watching/logs/1"),
        (Method::PUT, "watching/sharing"),
        (Method::PUT, "watching/favourites"),
    ] {
        let url = format!("/api/{path}");
        let request = client.request(method.clone(), format!("{URL}{url}"));
        let request = request.header("origin", ORIGIN).json(&json!({}));
        answers.add(format!("nobody {method} {url}"), request).await;
    }
    answers.outside(&asked);
    answers.compare("watching", include_str!("watching_answers.json"));
}
