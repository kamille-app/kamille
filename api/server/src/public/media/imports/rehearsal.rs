//! A library export from the file to the finished shelf, on the website's
//! routes and on the app's. The maintenance worker of the deployed service does
//! the matching and the adding. Every title is in the local catalogue, so
//! nothing is looked up: https requests have a closed port as their proxy.
use super::*;
use crate::public::{AppSession, app_books, app_imports, app_watching};
use axum::body::{Body, to_bytes};
use kamille_api::jobs::{self, check_ins::Plans};
use kamille_platform::{catalogue::Catalogue, files::FIXTURE};
use sqlx::postgres::PgConnectOptions;
use std::{io::Write, time::Duration};
use tower::ServiceExt;

const GOODREADS: &str = include_str!("fixtures/goodreads.csv");
const STORYGRAPH: &str = include_str!("fixtures/storygraph.csv");
const DIARY: &str = include_str!("fixtures/letterboxd-diary.csv");
const REVIEWS: &str = include_str!("fixtures/letterboxd-reviews.csv");
const WATCHLIST: &str = include_str!("fixtures/letterboxd-watchlist.csv");

const DRACULA: i32 = 970_004;
const WALDEN: i32 = 970_005;
const KID: &str = "97000000-0000-4000-8000-000000000002";
const RESTORED: &str = "97000000-0000-4000-8000-000000000003";

struct NoPlans;
impl Plans for NoPlans {
    async fn refresh(
        &self,
        _: &str,
        _: chrono::NaiveDate,
    ) -> Result<Option<(Uuid, chrono::NaiveDate)>, ()> {
        Ok(None)
    }
}

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is missing"))
}

async fn db(role: &str) -> PgPool {
    PgPool::connect_with(
        PgConnectOptions::new()
            .host("127.0.0.1")
            .port(setting("KM_IMPORTS_PORT").parse().unwrap())
            .username(role)
            .password(&setting("KM_IMPORTS_PASSWORD"))
            .database("km_imports"),
    )
    .await
    .unwrap()
}

/// The routes as one signed-in account sees them.
struct Client(Router);

impl Client {
    async fn new(user: &str) -> Self {
        let reader = db("km_imports_reader").await;
        Self(
            super::super::routes()
                .merge(app_imports::routes())
                .merge(app_books::routes())
                .merge(kamille_books::app_routes())
                .merge(kamille_books::web_routes())
                .merge(app_watching::routes())
                .merge(kamille_watching::app_routes())
                .layer(Extension(reader.clone()))
                .layer(Extension(Writer(Some(db("km_imports_writer").await))))
                .layer(Extension(Catalogue::new(db("km_imports_jobs").await)))
                .layer(Extension(User { id: user.into() }))
                .layer(Extension(AppSession::for_tests()))
                .with_state(reader),
        )
    }

    /// `route` is a method and an address. Only the app's routes read the key.
    async fn ask(&self, route: &str, body: Value, expected: u16) -> Value {
        let (method, path) = route.split_once(' ').unwrap();
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .header("idempotency-key", Uuid::new_v4().to_string())
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let response = self.0.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        assert_eq!(status.as_u16(), expected, "{route}: {value}");
        value
    }

    async fn get(&self, path: &str) -> Value {
        self.ask(&format!("GET {path}"), Value::Null, 200).await
    }

    /// The import once the worker is done with this step.
    async fn settled(&self, path: &str, busy: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..300 {
            let import = self.get(path).await;
            if !busy(&import) {
                return import;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        panic!("the worker did not finish {path}");
    }
}

/// Send the file as the browser and the phone do.
async fn send(ticket: &Value, mime: &str, bytes: &[u8]) -> String {
    let url = files::fixture_url(ticket["putUrl"].as_str().unwrap().into());
    assert_eq!(ticket["headers"]["Content-Type"], mime);
    assert_eq!(ticket["headers"]["Content-Length"], bytes.len().to_string());
    reqwest::Client::new()
        .put(&url)
        .header("content-type", mime)
        .body(bytes.to_vec())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    url
}

async fn erased(url: &str) -> bool {
    reqwest::get(url).await.unwrap().status() == StatusCode::NOT_FOUND
}

fn letterboxd() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in [
        ("diary.csv", DIARY),
        ("reviews.csv", REVIEWS),
        ("watchlist.csv", WATCHLIST),
        ("lists/silent.csv", "not read"),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The one object of a list whose field has this value.
fn one<'a>(list: &'a Value, pointer: &str, wanted: impl Into<Value>) -> &'a Value {
    let wanted = wanted.into();
    let mut found = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item.pointer(pointer) == Some(&wanted));
    let first = found
        .next()
        .unwrap_or_else(|| panic!("no {pointer} {wanted} in {list}"));
    assert!(found.next().is_none(), "two of {pointer} {wanted}");
    first
}

/// Compare only the fields that are named. 3 and 3.0 are the same number.
#[track_caller]
fn has(value: &Value, wanted: Value) {
    for (field, wanted) in wanted.as_object().unwrap() {
        let found = value
            .get(field)
            .unwrap_or_else(|| panic!("no {field} in {value}"));
        if wanted.is_number() && found.as_f64() == wanted.as_f64() {
            continue;
        }
        assert_eq!(found, wanted, "{field} of {value}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "scripts/queue-maintenance.sh provisions the database, the roles and Redis"]
async fn imports_from_start_to_finish() {
    app_watching::rehearsal::storage().await;
    assert!(FIXTURE.get().is_some());
    let worker = jobs::launch(
        &setting("KM_IMPORTS_WORKER_URL"),
        &setting("KM_IMPORTS_REDIS_URL"),
        false,
        kamille_platform::files::FileStore,
        NoPlans,
    )
    .await
    .unwrap();
    let web = Client::new("import-web").await;
    let app = Client::new("import-app").await;
    let on_the_web = async {
        web_books(&web).await;
        let import = web_films(&web).await;
        book_by_hand_on_the_web(&web).await;
        import
    };
    let in_the_app = async {
        app_books(&app).await;
        let import = app_films(&app).await;
        book_by_hand_in_the_app(&app).await;
        import
    };
    let (webs, apps) = tokio::join!(on_the_web, in_the_app);
    // Another account's import looks like one that never was.
    for (client, path, id) in [
        (&web, "/api/watching/imports", &apps),
        (&app, "/api/v1/watching/imports", &webs),
    ] {
        client
            .ask(&format!("GET {path}/{id}"), Value::Null, 404)
            .await;
    }
    worker.stop().await;
}

const CSV: &str = "text/csv";
const ZIP: &str = "application/zip";
/// The server reads one file at a time and turns a second one away.
static READING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Upload and match on the website. Answers with the import's address.
async fn matched_on_the_web(web: &Client, area: &str, bytes: &[u8]) -> (String, Value) {
    let books = area == "reading";
    let base = format!("/api/{area}/imports");
    let ticket = web
        .ask(
            &format!("POST {base}/upload"),
            json!({"sizeBytes":bytes.len()}),
            200,
        )
        .await;
    let url = send(&ticket, if books { CSV } else { ZIP }, bytes).await;
    let id = &ticket["uploadId"];
    let body = if books {
        json!({"uploadId":id,"isQueued":true})
    } else {
        json!({"uploadId":id,"fileName":"letterboxd-export.zip"})
    };
    let reading = READING.lock().await;
    let made = web.ask(&format!("POST {base}"), body.clone(), 200).await;
    assert!(erased(&url).await, "the file is kept after it was read");
    // The same upload can't be read twice.
    web.ask(&format!("POST {base}"), body, 409).await;
    drop(reading);
    let path = format!("{base}/{}", made["id"].as_str().unwrap());
    let import = web
        .settled(&path, |import| {
            import["isMatching"] == true || import["status"] == "matching"
        })
        .await;
    assert_eq!(import["status"], "preview", "{import}");
    (path, import)
}

async fn matched_in_the_app(app: &Client, area: &str, bytes: &[u8]) -> (String, Value) {
    let base = format!("/api/v1/{area}/imports");
    let ticket = app
        .ask(
            &format!("POST {base}/uploads"),
            json!({"sizeBytes":bytes.len()}),
            201,
        )
        .await;
    let body = json!({"uploadId":ticket["id"]});
    let reading = READING.lock().await;
    let early = app.ask(&format!("POST {base}"), body.clone(), 409).await;
    assert_eq!(early["error"]["code"], "not_uploaded");
    let url = send(&ticket, if area == "books" { CSV } else { ZIP }, bytes).await;
    let made = app.ask(&format!("POST {base}"), body, 201).await;
    drop(reading);
    assert_eq!(made["id"], ticket["id"]);
    assert!(erased(&url).await, "the file is kept after it was read");
    let current = app.get(&format!("{base}/current")).await;
    assert_eq!(current["import"]["id"], ticket["id"]);
    let path = format!("{base}/{}", ticket["id"].as_str().unwrap());
    let import = app
        .settled(&path, |import| import["status"] == "matching")
        .await;
    assert_eq!(import["status"], "ready", "{import}");
    (path, import)
}

async fn finished(client: &Client, path: &str) -> Value {
    let import = client
        .settled(path, |import| import["status"] == "running")
        .await;
    assert_eq!(import["status"], "done", "{import}");
    import
}

async fn web_books(web: &Client) {
    let shelf = "/api/reading/entries";
    // Giving up before the confirmation adds nothing.
    let (path, _) = matched_on_the_web(web, "reading", GOODREADS.as_bytes()).await;
    let gone = web.ask(&format!("DELETE {path}"), Value::Null, 200).await;
    assert_eq!(gone["deleted"], true);
    web.ask(&format!("GET {path}"), Value::Null, 404).await;
    assert_eq!(web.get(shelf).await["entries"], json!([]));

    let (path, import) = matched_on_the_web(web, "reading", GOODREADS.as_bytes()).await;
    let preview = &import["preview"];
    has(
        &preview["counts"],
        json!({"total":5,"new":3,"already":1,"unmatched":0,"invalid":1}),
    );
    let rows = &preview["rows"];
    has(
        one(rows, "/rowNumber", 2),
        json!({"title":"The Time Machine","author":"H. G. Wells","kind":"new","shelf":"Read",
            "rating":4,"finishedOn":"2024-03-02","hasReview":true}),
    );
    has(
        one(rows, "/rowNumber", 4),
        json!({"kind":"new","shelf":"Want to read","customShelf":"gothic"}),
    );
    // The same book twice in one file is added once.
    has(one(rows, "/rowNumber", 5), json!({"kind":"already"}));
    has(
        one(rows, "/rowNumber", 6),
        json!({"kind":"invalid","invalidReason":"Book Id is missing"}),
    );

    let choose = format!("POST {path}/match");
    web.ask(
        &choose,
        json!({"rowNumber":6,"hardcoverBookId":DRACULA}),
        400,
    )
    .await;
    let corrected = web
        .ask(
            &choose,
            json!({"rowNumber":4,"hardcoverBookId":DRACULA}),
            200,
        )
        .await;
    has(
        &corrected["counts"],
        json!({"new":3,"already":1,"invalid":1}),
    );

    let confirm = format!("POST {path}/confirm");
    let started = web.ask(&confirm, Value::Null, 200).await;
    assert_eq!(started["status"], "running");
    let import = finished(web, &path).await;
    has(
        &import["summary"],
        json!({"total":5,"imported":3,"already":1,"invalid":1,"unmatched":0,"failed":0,"failures":[]}),
    );
    web.ask(
        &choose,
        json!({"rowNumber":4,"hardcoverBookId":DRACULA}),
        409,
    )
    .await;

    let shelf_now = web.get(shelf).await;
    let entries = &shelf_now["entries"];
    assert_eq!(entries.as_array().unwrap().len(), 3);
    let read = one(entries, "/book/title", "The Time Machine");
    has(
        read,
        json!({"status":"read","rating":4.0,"review":"*Short*, and sharp","privateNotes":"Lent out",
            "owned":true,"visibility":"private","addedAt":"2024-01-05T00:00:00.000Z"}),
    );
    assert_eq!(read["sessions"].as_array().unwrap().len(), 1);
    has(
        &read["sessions"][0],
        json!({"startedOn":null,"finishedOn":"2024-03-02"}),
    );
    let reading = one(entries, "/book/title", "Middlemarch");
    has(reading, json!({"status":"currently_reading","rating":null}));
    has(&reading["sessions"][0], json!({"finishedOn":null}));
    // The correction, not the book the file named.
    let wanted = one(entries, "/book/hardcoverBookId", DRACULA);
    has(wanted, json!({"status":"want_to_read","sessions":[]}));

    // What was added stays when the finished import is deleted, and goes one by one.
    web.ask(&format!("DELETE {path}"), Value::Null, 200).await;
    let entry = wanted["id"].as_str().unwrap();
    web.ask(&format!("DELETE {shelf}/{entry}"), Value::Null, 200)
        .await;
    let left = web.get(shelf).await;
    assert_eq!(left["entries"].as_array().unwrap().len(), 2);
}

async fn app_books(app: &Client) {
    let shelf = "/api/v1/books";
    let (path, import) = matched_in_the_app(app, "books", STORYGRAPH.as_bytes()).await;
    has(
        &import,
        json!({"source":"storygraph","addsToHardcoverCount":0,"addsWatchCount":0,"contents":null,"result":null}),
    );
    has(
        &import["counts"],
        json!({"new":1,"alreadyAdded":0,"needsChoice":2,"leftOut":0,"unreadable":1}),
    );
    app.ask(&format!("DELETE {path}"), Value::Null, 204).await;
    app.ask(&format!("GET {path}"), Value::Null, 404).await;
    assert_eq!(app.get(shelf).await["items"], json!([]));

    let (path, _) = matched_in_the_app(app, "books", STORYGRAPH.as_bytes()).await;
    let rows = app.get(&format!("{path}/rows")).await;
    let rows = &rows["items"];
    has(
        one(rows, "/id", "2"),
        json!({"title":"The Time Machine","state":"new","status":"read","finishedOn":"2023-01-30",
            "rating":4.5,"hasReview":true}),
    );
    assert_eq!(one(rows, "/id", "2")["match"]["id"], "970001");
    has(
        one(rows, "/id", "3"),
        json!({"state":"needs_choice","status":"paused","match":null}),
    );
    has(
        one(rows, "/id", "5"),
        json!({"state":"unreadable","problem":"Read Status is not one Kamille knows"}),
    );
    let refused = app
        .ask(
            &format!("PATCH {path}/rows/5"),
            json!({"matchId":"970003"}),
            422,
        )
        .await;
    assert_eq!(refused["error"]["code"], "invalid_request");
    let row = app
        .ask(
            &format!("PATCH {path}/rows/3"),
            json!({"matchId":"970002"}),
            200,
        )
        .await;
    has(&row, json!({"id":"3","state":"new"}));
    assert_eq!(row["match"]["title"], "Middlemarch");
    has(
        &app.get(&path).await["counts"],
        json!({"new":2,"needsChoice":1,"unreadable":1}),
    );

    let start = format!("POST {path}/start");
    let started = app.ask(&start, Value::Null, 200).await;
    assert_eq!(started["id"], path.rsplit('/').next().unwrap());
    let import = finished(app, &path).await;
    assert_eq!(
        import["result"],
        json!({"addedCount":2,"alreadyAddedCount":0,"skippedCount":2,"failedCount":0,"failures":[]})
    );
    let late = app.ask(&format!("GET {path}/rows"), Value::Null, 409).await;
    assert_eq!(late["error"]["code"], "import_started");

    let shelf_now = app.get(shelf).await;
    let items = &shelf_now["items"];
    assert_eq!(items.as_array().unwrap().len(), 2);
    let read = one(items, "/id", "970001");
    has(
        read,
        json!({"title":"The Time Machine","status":"read","rating":4.5,"review":"Worth a second read",
            "isOwned":true,"visibility":"private","lastFinishedOn":"2023-01-30"}),
    );
    has(
        &read["reads"][0],
        json!({"startedOn":"2023-01-01","finishedOn":"2023-01-30","finishedOnPrecision":"day"}),
    );
    let paused = one(items, "/id", "970002");
    has(paused, json!({"status":"paused","rating":null}));
    has(
        &paused["reads"][0],
        json!({"startedOn":"2023-02-02","finishedOn":null}),
    );
    let refused = app.ask(&format!("DELETE {path}"), Value::Null, 409).await;
    assert_eq!(refused["error"]["code"], "import_started");
    app.ask(&format!("DELETE {shelf}/970002"), Value::Null, 204)
        .await;
    assert_eq!(app.get(shelf).await["items"].as_array().unwrap().len(), 1);
}

async fn web_films(web: &Client) -> String {
    let shelf = "/api/watching/entries";
    let (path, _) = matched_on_the_web(web, "watching", &letterboxd()).await;
    let gone = web.ask(&format!("DELETE {path}"), Value::Null, 200).await;
    assert_eq!(gone["deleted"], true);
    web.ask(&format!("GET {path}"), Value::Null, 404).await;
    assert_eq!(web.get(shelf).await["entries"], json!([]));

    let (path, import) = matched_on_the_web(web, "watching", &letterboxd()).await;
    has(
        &import["counts"],
        json!({"watches":3,"reviews":1,"watchlist":2,"ignoredFiles":1,"unreadableRows":1}),
    );
    let films = web.get(&format!("{path}?view=films")).await;
    has(
        &films,
        json!({"needsCount":0,"matchedCount":4,"importableFilms":4,"importableWatches":3,"skipCount":0}),
    );
    let kid = one(&films["matched"], "/name", "The Kid");
    // The website has ratings in half stars.
    has(
        kid,
        json!({"year":1921,"titleId":KID,"watches":1,"rating":6}),
    );
    let choose = format!("POST {path}/match");
    let corrected = web
        .ask(&choose, json!({"key":kid["key"],"titleId":RESTORED}), 200)
        .await;
    has(&corrected["film"], json!({"titleId":RESTORED}));
    let other = &one(&films["matched"], "/name", "Sherlock Jr.")["key"];
    web.ask(&choose, json!({"key":other,"skip":true}), 200)
        .await;
    let films = web.get(&format!("{path}?view=films")).await;
    has(
        &films,
        json!({"importableFilms":3,"importableWatches":3,"skipCount":1}),
    );

    let started = web
        .ask(&format!("POST {path}/confirm"), Value::Null, 200)
        .await;
    assert_eq!(started["status"], "running");
    let import = finished(web, &path).await;
    has(
        &import["summary"],
        json!({"added":3,"already":0,"skipped":1,"notFound":0,"failed":0,"failures":[],
            "ignoredFiles":1,"unreadableRows":1}),
    );

    // A finished import of films can't be deleted, one of books can.
    let kept = web.ask(&format!("DELETE {path}"), Value::Null, 409).await;
    assert_eq!(
        kept["error"],
        "This import is finished, so it can't be removed."
    );
    let shelf_now = web.get(shelf).await;
    let entries = &shelf_now["entries"];
    assert_eq!(entries.as_array().unwrap().len(), 3);
    has(
        one(entries, "/title/title", "Nosferatu"),
        json!({"status":"watched","rating":10}),
    );
    has(
        one(entries, "/title/id", RESTORED),
        json!({"status":"watched","rating":6}),
    );
    has(
        one(entries, "/title/title", "Metropolis"),
        json!({"status":"watchlist","rating":null}),
    );
    let diary = web.get("/api/watching/diary").await;
    let logs = &diary["logs"];
    assert_eq!(logs.as_array().unwrap().len(), 3);
    has(
        one(logs, "/watchedOn", "2024-12-01"),
        json!({"rating":10,"rewatch":true,"review":"Still the shadow, still the stairs."}),
    );
    has(
        one(logs, "/watchedOn", "2024-10-31"),
        json!({"rating":9,"rewatch":false,"tags":["silent","horror"]}),
    );
    path.rsplit('/').next().unwrap().to_owned()
}

async fn app_films(app: &Client) -> String {
    let shelf = "/api/v1/watching/titles";
    let (path, _) = matched_in_the_app(app, "watching", &letterboxd()).await;
    app.ask(&format!("DELETE {path}"), Value::Null, 204).await;
    app.ask(&format!("GET {path}"), Value::Null, 404).await;
    assert_eq!(app.get(shelf).await["items"], json!([]));

    let (path, import) = matched_in_the_app(app, "watching", &letterboxd()).await;
    has(
        &import,
        json!({"source":"letterboxd","addsWatchCount":3,"result":null}),
    );
    has(
        &import["counts"],
        json!({"new":4,"needsChoice":0,"leftOut":0}),
    );
    has(
        &import["contents"],
        json!({"watchCount":3,"reviewCount":1,"watchlistCount":2,"ignoredFileCount":1}),
    );
    let rows = app.get(&format!("{path}/rows")).await;
    let kid = one(&rows["items"], "/title", "The Kid");
    has(
        kid,
        json!({"year":1921,"state":"new","status":"watched","rating":3,"watchCount":1}),
    );
    assert_eq!(kid["match"]["id"], KID);
    let choose = |id: &Value| format!("PATCH {path}/rows/{}", id.as_str().unwrap());
    app.ask(&choose(&kid["id"]), json!({"matchId":Uuid::nil()}), 422)
        .await;
    let row = app
        .ask(&choose(&kid["id"]), json!({"matchId":RESTORED}), 200)
        .await;
    assert_eq!(row["match"]["id"], RESTORED);
    let other = &one(&rows["items"], "/title", "Sherlock Jr.")["id"];
    let row = app.ask(&choose(other), json!({"matchId":null}), 200).await;
    assert_eq!(row["state"], "left_out");

    app.ask(&format!("POST {path}/start"), Value::Null, 200)
        .await;
    let import = finished(app, &path).await;
    has(
        &import["result"],
        json!({"addedCount":3,"alreadyAddedCount":0,"skippedCount":1,"failedCount":0,"failures":[]}),
    );

    let titles = app.get(shelf).await;
    let items = &titles["items"];
    assert_eq!(items.as_array().unwrap().len(), 3);
    has(
        &one(items, "/title", "Nosferatu")["entry"],
        json!({"status":"watched","rating":5,"watchCount":2,"lastWatchedOn":"2024-12-01"}),
    );
    has(
        &one(items, "/id", RESTORED)["entry"],
        json!({"status":"watched","rating":3,"watchCount":1}),
    );
    has(
        &one(items, "/title", "Metropolis")["entry"],
        json!({"status":"watchlist","rating":null,"watchCount":0}),
    );
    let diary = app.get("/api/v1/watching/diary").await;
    let items = diary["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    has(
        &items[0],
        json!({"watchedOn":"2024-12-01","rating":5,"isRewatch":true,
            "review":"Still the shadow, still the stairs."}),
    );
    has(
        &items[1],
        json!({"watchedOn":"2024-10-31","rating":4.5,"isRewatch":false,"tags":["silent","horror"]}),
    );
    has(&items[2], json!({"watchedOn":"2024-05-05","rating":3}));
    let refused = app.ask(&format!("DELETE {path}"), Value::Null, 409).await;
    assert_eq!(refused["error"]["code"], "import_started");
    path.rsplit('/').next().unwrap().to_owned()
}

async fn book_by_hand_on_the_web(web: &Client) {
    let shelf = "/api/reading/entries";
    let added = web
        .ask(
            &format!("POST {shelf}"),
            json!({"hardcoverBookId":WALDEN,"status":"read","finishedOn":"2024-06-01"}),
            201,
        )
        .await;
    let entry = &added["entry"];
    assert_eq!(entry["book"]["title"], "Walden");
    has(entry, json!({"status":"read"}));
    let read = &entry["sessions"][0];
    has(read, json!({"startedOn":null,"finishedOn":"2024-06-01"}));
    let correct = format!(
        "PATCH /api/reading/sessions/{}",
        read["id"].as_str().unwrap()
    );
    let days = json!({"startedOn":"2024-05-20","finishedOn":"2024-06-03","expectedVersion":read["version"]});
    web.ask(&correct, days.clone(), 200).await;
    web.ask(&correct, days, 409).await;
    let path = format!("{shelf}/{}", entry["id"].as_str().unwrap());
    let entry = web.get(&path).await;
    let reads = entry["entry"]["sessions"].as_array().unwrap();
    assert_eq!(reads.len(), 1);
    has(
        &reads[0],
        json!({"startedOn":"2024-05-20","finishedOn":"2024-06-03"}),
    );
}

async fn book_by_hand_in_the_app(app: &Client) {
    let path = format!("/api/v1/books/{WALDEN}");
    let book = app
        .ask(
            &format!("PUT {path}/status"),
            json!({"status":"read","date":"2024-06-01"}),
            201,
        )
        .await;
    has(
        &book,
        json!({"title":"Walden","status":"read","lastFinishedOn":"2024-06-01"}),
    );
    let read = &book["reads"][0];
    let correct = format!("PATCH {path}/reads/{}", read["id"].as_str().unwrap());
    let days =
        json!({"startedOn":"2024-05-20","finishedOn":"2024-06-03","version":read["version"]});
    let book = app.ask(&correct, days.clone(), 200).await;
    assert_eq!(book["reads"].as_array().unwrap().len(), 1);
    has(
        &book["reads"][0],
        json!({"startedOn":"2024-05-20","finishedOn":"2024-06-03","finishedOnPrecision":"day"}),
    );
    app.ask(&correct, days, 409).await;
    assert_eq!(app.get(&path).await["lastFinishedOn"], "2024-06-03");
}
