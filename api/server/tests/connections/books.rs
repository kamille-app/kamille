//! What the website and the app show and keep when they have to ask Hardcover: a search and
//! a book that is not here yet. Each answer, each request to Hardcover and each row that
//! comes from it is in `books.txt`.
use crate::site::{KEY, Site};
use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{NaiveDateTime, Timelike, Utc};
use kamille_api::integration_key::Key;
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, fmt::Write};
use uuid::Uuid;

const BOOKS: &str = include_str!("books.sql");
const CATALOGUE: &str = "synthetic-catalogue-token";

/// Hardcover, as far as it is asked about books. Returns what to note of the request.
/// A push of the shelf can start meanwhile, and its requests are neither noted nor
/// answered.
pub fn hardcover(token: &str, asked: &Value) -> Option<(String, Response)> {
    if let Some(refresh) = asked["refresh_token"].as_str() {
        // `…-refresh`, then `…-refresh-2` and `…-refresh-3`, which is refused.
        let (who, left) = refresh.split_once("-refresh").unwrap();
        let next = match left {
            "" => 2,
            "-2" => 3,
            _ => {
                let refused = Json(json!({"error":"invalid_grant"}));
                return Some((
                    refresh.into(),
                    (StatusCode::BAD_REQUEST, refused).into_response(),
                ));
            }
        };
        let pair = json!({"access_token":format!("{who}-access-{next}"),"refresh_token":format!("{who}-refresh-{next}"),
            "expires_in":7200,"scope":"read write"});
        return Some((refresh.into(), Json(pair).into_response()));
    }
    if asked.is_null() {
        // This is where a redirect leads, and nobody goes there.
        return Some(("something else".into(), refused(404)));
    }
    let (query, variables) = (asked["query"].as_str()?, &asked["variables"]);
    let name = query.trim_start().strip_prefix("query ")?;
    let name = name.split(|c: char| !c.is_alphanumeric()).next()?;
    let reply = match name {
        "KamilleSearch" => found(token, variables["query"].as_str()?),
        "KamilleBooksByIds" => books(variables["ids"][0].as_i64()?),
        _ => return None,
    };
    // Searches without a list of their own find nothing.
    Some((format!("{name} {variables} {token}"), reply))
}

fn refused(status: u16) -> Response {
    (StatusCode::from_u16(status).unwrap(), "Not now").into_response()
}

fn found(token: &str, query: &str) -> Response {
    let hits = match query {
        "heron" => json!([
            {"id":"910002","title":" Heron Two, revised ","author_names":["Author 2"," Author 2 ","","Another"],
             "pages":"220","release_year":2002,"image":{"url":"https://covers.invalid/heron-2"},"slug":"heron-two",
             "featured_series":{"name":"Birds"},"featured_series_position":2.5,"audio_seconds":7200,"subtitle":"A bird"},
            {"id":920010,"title":"Heron New","author_names":["New"],"pages":0,"release_year":4000,
             "image":{"url":"http://covers.invalid/new"},"featured_series":{"series":{"name":"Water"},"details":"Book one"}},
            {"id":910001,"title":"Heron One of Hardcover","author_names":["Changed"],"pages":1},
            {"id":0,"title":"Nothing"},
            {"id":920011,"title":"  ","author_names":["No title"]},
            {"id":"920012x","title":"No number"}
        ]),
        "dozen" => (1..=12)
            .map(|n| json!({"id":930000+n,"title":format!("Dozen {n}")}))
            .collect(),
        "wrong" => {
            return Json(
                json!({"data":{"search":{"results":{"hits":[]}}},"errors":[{"message":"no"}]}),
            )
            .into_response();
        }
        "odd" => {
            return Json(json!({"data":{"search":{"error":"no","results":{"hits":[{"document":{"id":1,"title":"Odd"}}]}}}}))
                .into_response();
        }
        "broken" => return "not JSON".into_response(),
        "moved" => {
            return (
                StatusCode::FOUND,
                [(header::LOCATION, "/api.hardcover.app/moved")],
            )
                .into_response();
        }
        "limited" => return refused(429),
        "refused" | "oi" | "gull" => return refused(500),
        "revoked" => return refused(401),
        // The keys of this number are good, and older ones are not.
        "stale 2" if !token.ends_with("-2") => return refused(401),
        "stale 3" if !token.ends_with("-3") => return refused(401),
        "stale 2" | "stale 3" => json!([{"id":"920010","title":"Heron New"}]),
        _ => json!([]),
    };
    let hits: Vec<_> = hits
        .as_array()
        .unwrap()
        .iter()
        .map(|document| json!({"document":document}))
        .collect();
    Json(json!({"data":{"search":{"ids":[],"error":null,"results":{"hits":hits}}}})).into_response()
}

fn books(id: i64) -> Response {
    let rows = match id {
        920_001 => {
            json!([{"id":920001,"title":" Kestrel ","subtitle":" ","slug":"kestrel","pages":300,"audio_seconds":"3600",
            "release_year":2020,"cached_image":{"url":"https://covers.invalid/cached"},
            "default_cover_edition":{"id":2,"image":{"url":"https://covers.invalid/kestrel"}},
            "default_physical_edition_id":8801,"default_cover_edition_id":8802,
            "default_physical_edition":{"id":1,"isbn_10":"0000920018","isbn_13":"9780000920010","pages":310,"audio_seconds":1,"image":null},
            "featured_book_series":{"position":1.5,"details":null,"series":{"name":"Falcons"}},
            "contributions":[{"contribution":"Translator","author":{"name":"Tess"}},{"contribution":null,"author":{"name":"Kit"}},
              {"contribution":"author","author":{"name":"Kit"}},{"contribution":"Author","author":{"name":"Kay"}}]}])
        }
        920_002 => json!([]),
        920_004 => json!([{"id":920004,"title":null}]),
        920_005 => {
            json!([{"id":5,"title":"Another"},{"id":"920005","title":"Merlin","contributions":[{"contribution":"Editor","author":{"name":"Ed"}}],
            "default_audio_edition_id":8805,"release_year":0,"cached_image":{"url":"http://covers.invalid/merlin"}}])
        }
        910_002 => {
            json!([{"id":910002,"title":"Heron Two, complete","pages":222,"contributions":[{"author":{"name":"Author 2"}}]}])
        }
        _ => return refused(500),
    };
    Json(json!({"data":{"books":rows}})).into_response()
}

/// What a new visit changes gets a name.
struct Notes {
    text: String,
    ids: HashMap<Uuid, usize>,
    id: Regex,
    time: Regex,
    rows: HashMap<(String, String), Value>,
}
impl Notes {
    async fn new(site: &Site) -> Self {
        let mut notes = Self {
            text: String::new(),
            ids: HashMap::new(),
            id: Regex::new("[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}").unwrap(),
            time: Regex::new(r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(\.\d+)?Z?").unwrap(),
            rows: HashMap::new(),
        };
        notes.changes(site).await;
        notes.text.clear();
        notes.ids.clear();
        notes
    }
    fn name(&mut self, text: &str) -> String {
        let now = Utc::now().naive_utc();
        let text = self.time.replace_all(text, |found: &Captures| {
            let plain = found[0].trim_end_matches('Z').replace(' ', "T");
            let hours = (plain.parse::<NaiveDateTime>().unwrap() - now).num_minutes() as f64 / 60.0;
            match hours.round() {
                0.0 => "<now>".into(),
                near if near.abs() < 24.0 => format!("<now {near:+} h>"),
                _ => found[0].to_owned(),
            }
        });
        let text = text.replace(&now.date().to_string(), "<today>");
        let text = self.id.replace_all(&text, |found: &Captures| {
            // Those of both files say what they are.
            if found[0][1..].starts_with("0000000-") || found[0][2..].starts_with("000000-") {
                return found[0].to_owned();
            }
            let next = self.ids.len() + 1;
            format!(
                "<id {}>",
                self.ids.entry(found[0].parse().unwrap()).or_insert(next)
            )
        });
        text.into_owned()
    }
    /// The rows that are new or other than before.
    async fn changes(&mut self, site: &Site) {
        let key = Key::parse(KEY).unwrap();
        let mut rows = site.rows().await;
        rows.retain(|(table, _)| {
            [
                "books",
                "reading_entries",
                "reading_sessions",
                "integration_accounts",
                "integration_credentials",
                "notifications",
                "storage_files",
                "storage_erasures",
            ]
            .contains(&table.as_str())
        });
        rows.sort_by_key(|(table, row)| {
            (
                table.clone(),
                row["hardcover_book_id"].as_i64(),
                row["user_id"].to_string(),
            )
        });
        let mut all = HashMap::new();
        for (table, mut row) in rows {
            let id = format!("{} {}", row["id"], row["activity_id"]);
            for kind in ["access_token", "refresh_token"] {
                if let (Some(text), Some(iv)) = (
                    row[format!("{kind}_enc")].as_str(),
                    row[format!("{kind}_iv")].as_str(),
                ) {
                    let open = json!(key.open(text, iv).unwrap());
                    let fields = row.as_object_mut().unwrap();
                    fields.remove(&format!("{kind}_iv"));
                    fields.insert(format!("{kind}_enc"), open);
                }
            }
            let line = match self.rows.get(&(table.clone(), id.clone())) {
                Some(old) if *old == row => None,
                Some(old) => {
                    let changed: Map<_, _> = row
                        .as_object()
                        .unwrap()
                        .iter()
                        .filter(|(name, value)| old[*name] != **value)
                        .map(|(name, value)| (name.clone(), value.clone()))
                        .collect();
                    Some(format!("  ~ {table} {id} {}", Value::Object(changed)))
                }
                None => {
                    let mut set = row.clone();
                    set.as_object_mut()
                        .unwrap()
                        .retain(|_, value| !value.is_null());
                    Some(format!("  + {table} {set}"))
                }
            };
            if let Some(line) = line {
                let line = self.name(&line);
                writeln!(self.text, "{line}").unwrap();
            }
            all.insert((table, id), row);
        }
        let mut lost: Vec<_> = self
            .rows
            .keys()
            .filter(|key| !all.contains_key(*key))
            .collect();
        lost.sort();
        for (table, id) in lost {
            writeln!(self.text, "  - {table} {id}").unwrap();
        }
        self.rows = all;
    }
    async fn ask(&mut self, site: &Site, who: &str, route: &str, body: Value) -> u16 {
        let mut request = site.request(who, route);
        if !body.is_null() {
            request = request.json(&body);
        }
        // The same request has the same key.
        let key = Uuid::new_v5(
            &Uuid::NAMESPACE_URL,
            format!("{who} {route} {body}").as_bytes(),
        );
        if who == "app" {
            request = request.header("idempotency-key", key.to_string());
        }
        let reply = request.send().await.unwrap();
        let (status, headers) = (reply.status().as_u16(), reply.headers().clone());
        let answer = reply.text().await.unwrap();
        let sent = if body.is_null() {
            String::new()
        } else {
            format!(" {body}")
        };
        writeln!(self.text, "{who}: {route}{sent}").unwrap();
        for request in site.outside.take() {
            writeln!(self.text, "  asked {request}").unwrap();
        }
        let answer = match serde_json::from_str::<Value>(&answer) {
            Ok(value) => value.to_string(),
            Err(_) => format!("{answer:?}"),
        };
        let mut line = format!("  {status} {answer}");
        for name in ["retry-after", "idempotency-replayed"] {
            if let Some(value) = headers.get(name) {
                write!(line, " {name}: {}", value.to_str().unwrap()).unwrap();
            }
        }
        let line = self.name(&line);
        writeln!(self.text, "{line}").unwrap();
        self.changes(site).await;
        status
    }
    async fn search(&mut self, site: &Site, who: &str, query: &str) -> u16 {
        let route = match who {
            "app" => format!("GET /api/v1/books/search?q={query}"),
            _ => format!("GET /api/reading/search?q={query}"),
        };
        self.ask(site, who, &route, Value::Null).await
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn hardcover_finds_and_adds_books() {
    // No day may end in between.
    while (Utc::now().hour(), Utc::now().minute()) >= (23, 57) {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    let mut found = String::new();
    for token in [None, Some(CATALOGUE)] {
        let settings: Vec<_> = token
            .map(|token| ("HARDCOVER_CATALOG_TOKEN", token))
            .into_iter()
            .collect();
        let site = Site::start_as(true, None, &settings).await;
        site.outside.books.set(hardcover).unwrap();
        sqlx::raw_sql(BOOKS).execute(&site.owner).await.unwrap();
        let mut notes = Notes::new(&site).await;
        if token.is_some() {
            shared(&site, &mut notes).await;
        } else {
            own(&site, &mut notes).await;
        }
        assert_eq!(*site.lost.lock().unwrap(), 0);
        let kind = if token.is_some() { "with" } else { "without" };
        writeln!(found, "--- {kind} a token for everybody\n{}", notes.text).unwrap();
    }
    let stored = include_str!("books.txt");
    if found != stored {
        let file = concat!(env!("CARGO_TARGET_TMPDIR"), "/connections-books.txt");
        std::fs::write(file, &found).unwrap();
        panic!(
            "Hardcover is used differently. Compare {file} with books.txt.\n{}",
            kamille_platform::stored::difference(stored, &found)
        );
    }
}

/// Everybody searches and adds with the keys of their own connection.
async fn own(site: &Site, notes: &mut Notes) {
    for who in ["web", "app"] {
        for query in [
            "heron",
            "%20Heron%20",
            "dozen",
            "nothing",
            "refused",
            "limited",
            "wrong",
            "odd",
            "broken",
            "moved",
            "oi",
            "gull",
            "plover",
            "978-0000910035",
            "9780000999999",
            "000091003x",
            "%20",
        ] {
            notes.search(site, who, query).await;
        }
    }
    notes
        .ask(
            site,
            "web",
            "GET /api/reading/search?q=plover&source=provider",
            Value::Null,
        )
        .await;
    notes
        .ask(site, "web", "GET /api/reading/catalog", Value::Null)
        .await;
    notes.search(site, "new", "heron").await;

    for (id, sent) in [
        (920_001, json!({"status":"currently_reading"})),
        (920_001, json!({"status":"read"})),
        (920_002, json!({})),
        (920_003, json!({})),
        (920_004, json!({})),
        (920_005, json!({"status":"read"})),
        // Known, then known in part, then one that was removed while it was read.
        (910_003, json!({"status":"read","finishedOn":"2026-03-01"})),
        (910_002, json!({"status":"paused"})),
        // Known in part, while Hardcover is away.
        (910_013, json!({"status":"paused"})),
        (910_007, json!({"status":"read"})),
        (910_007, json!({"status":"paused"})),
        // Two more, each paused for some time.
        (910_011, json!({"status":"currently_reading"})),
        (910_012, json!({"status":"paused"})),
    ] {
        let mut sent = sent;
        sent["hardcoverBookId"] = json!(id);
        notes
            .ask(site, "web", "POST /api/reading/entries", sent)
            .await;
    }
    notes
        .ask(
            site,
            "new",
            "POST /api/reading/entries",
            json!({"hardcoverBookId":920001}),
        )
        .await;
    notes
        .ask(
            site,
            "new",
            "POST /api/reading/entries",
            json!({"hardcoverBookId":920006}),
        )
        .await;
    for (id, sent) in [
        (920_001, json!({"status":"reading","date":"2026-03-01"})),
        (920_001, json!({"status":"reading","date":"2026-03-01"})),
        (920_002, json!({"status":"want_to_read","date":null})),
        (920_003, json!({"status":"want_to_read","date":null})),
        (920_004, json!({"status":"want_to_read","date":null})),
        (910_008, json!({"status":"read","date":null})),
        // Removed, with a read still open. The website resumes that one, the app refuses.
        (910_007, json!({"status":"read","date":"2026-03-02"})),
    ] {
        notes
            .ask(site, "app", &format!("PUT /api/v1/books/{id}/status"), sent)
            .await;
    }

    // New keys for each, then the connection of each is lost.
    notes.search(site, "web", "stale%202").await;
    notes.search(site, "web", "revoked").await;
    notes.search(site, "web", "heron").await;
    notes.search(site, "app", "stale%203").await;
    notes.search(site, "app", "revoked").await;
    notes.search(site, "app", "heron").await;
}

/// Accounts without a working connection use the token of the installation.
async fn shared(site: &Site, notes: &mut Notes) {
    sqlx::query("UPDATE public.integration_accounts SET status=CASE user_id WHEN 'web' THEN 'error' ELSE 'revoked' END WHERE provider_slug='hardcover' AND user_id<>'stays'")
        .execute(&site.owner)
        .await
        .unwrap();
    notes.changes(site).await;
    notes.text.clear();
    notes
        .ask(site, "web", "GET /api/reading/catalog", Value::Null)
        .await;
    // Found once for everybody, whatever the spaces and the case.
    for (who, query) in [
        ("new", "dozen"),
        ("web", "%20DOZEN"),
        // Its own keys are lost, so it is asked with those of everybody too.
        ("web", "nothing"),
        ("app", "dozen"),
        ("app", "heron"),
        ("new", "heron"),
        ("web", "heron"),
        ("new", "revoked"),
        ("new", "revoked"),
        ("app", "refused"),
    ] {
        notes.search(site, who, query).await;
    }
    notes
        .ask(
            site,
            "new",
            "POST /api/reading/entries",
            json!({"hardcoverBookId":920005}),
        )
        .await;
    notes
        .ask(
            site,
            "web",
            "POST /api/reading/entries",
            json!({"hardcoverBookId":920006}),
        )
        .await;
    // Twenty searches a minute that Hardcover has to answer, for each account.
    let mut counts = [0; 2];
    for (at, who) in ["new", "app"].into_iter().enumerate() {
        loop {
            let length = notes.text.len();
            let status = notes
                .search(site, who, &format!("more%20{who}%20{}", counts[at]))
                .await;
            if status == 429 {
                break;
            }
            // Each is like the one before it.
            notes.text.truncate(length);
            counts[at] += 1;
        }
    }
    writeln!(notes.text, "{counts:?} more searches before that").unwrap();
    notes.search(site, "new", "dozen").await;
}
