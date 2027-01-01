use super::{
    check, database,
    direct_busy::{come_back, hold, reads, tool, turns},
    direct_connector_handshake::grant,
    direct_sharing::{Person, Way, body},
};
use reqwest::{Method, RequestBuilder, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// What the changes below write to. Reading these tables still works.
const TABLES: [&str; 8] = [
    "reading_entries",
    "reading_imports",
    "reading_sessions",
    "storage_files",
    "user_social_settings",
    "watch_entries",
    "watch_logs",
    "watching_imports",
];
const FILM: &str = "20170000-0000-4000-b000-000000000003";
const SHOW: &str = "20170000-0000-4000-b000-000000000004";

/// Changes of books, films, shows and their imports while the database is busy.
pub async fn run(person: &Person<'_>, friend: &Person<'_>) {
    let keys: [Uuid; 8] = std::array::from_fn(|_| Uuid::new_v4());
    let app = |key: usize, method: Method, path: &str, sent: Value| {
        keyed(person, keys[key], method, path, sent)
    };
    let web = |method: Method, path: &str, sent: Value| person.send(Way::Web, method, path, sent);
    let entry = format!("reading/entries/{}", person.reading(1));
    let film = body(
        web(Method::POST, "watching/entries", json!({"titleId":FILM})),
        201,
    )
    .await;
    let film = film["entry"]["id"].as_str().unwrap().to_owned();
    // What each is, when it works, and how it is sent.
    let changes = || -> [(u16, RequestBuilder); 15] {
        [
            (
                200,
                app(0, Method::PATCH, "books/990002", json!({"rating":4})),
            ),
            (200, web(Method::PATCH, &entry, json!({"review":"Busy"}))),
            (
                201,
                app(
                    1,
                    Method::POST,
                    "books/990001/reads",
                    json!({"id":keys[1],"startedOn":"2024-01-01","finishedOn":"2024-01-05"}),
                ),
            ),
            (
                201,
                app(
                    2,
                    Method::POST,
                    "watching/diary",
                    json!({"id":keys[2],"titleId":FILM,"watchedOn":"2026-03-01"}),
                ),
            ),
            (
                200,
                web(
                    Method::PATCH,
                    &format!("watching/entries/{film}"),
                    json!({"rating":8}),
                ),
            ),
            (
                201,
                web(
                    Method::POST,
                    &format!("{entry}/sessions"),
                    json!({"startedOn":"2023-01-01","finishedOn":"2023-01-05"}),
                ),
            ),
            (
                201,
                web(Method::POST, "watching/entries", json!({"titleId":SHOW})),
            ),
            (
                201,
                web(
                    Method::POST,
                    "watching/logs",
                    json!({"titleId":FILM,"watchedOn":"2026-03-02"}),
                ),
            ),
            (
                201,
                app(
                    3,
                    Method::POST,
                    "books/990002/reads",
                    json!({"id":keys[3],"startedOn":"2024-02-01","finishedOn":"2024-02-05"}),
                ),
            ),
            (
                200,
                web(
                    Method::POST,
                    "watching/imports/upload",
                    json!({"sizeBytes":100}),
                ),
            ),
            (
                200,
                app(
                    4,
                    Method::PUT,
                    "books/990001/status",
                    json!({"status":"paused","date":null}),
                ),
            ),
            (
                200,
                app(
                    5,
                    Method::PATCH,
                    &format!("watching/titles/{FILM}"),
                    json!({"isFavorite":true}),
                ),
            ),
            (
                200,
                app(
                    6,
                    Method::PUT,
                    "watching/top-picks/movie",
                    json!({"titleIds":[FILM]}),
                ),
            ),
            (
                201,
                app(
                    7,
                    Method::POST,
                    "watching/imports/uploads",
                    json!({"sizeBytes":100}),
                ),
            ),
            (
                200,
                web(
                    Method::PUT,
                    "watching/sharing",
                    json!({"defaultVisibility":"followers","applyToShelf":true}),
                ),
            ),
        ]
    };
    let auth = PgPool::connect(&database("auth", "AUTH_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let writer = PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let seen = turns(friend, &auth, &writer, &TABLES, changes).await;
    let more = [
        "reading_entries",
        "reading_sessions",
        "storage_files",
        "watch_entries",
        "watch_logs",
    ]
    .map(|table| seen.more(person.id, table));
    assert_eq!(more, [0, 3, 2, 1, 2]);
    assert!(seen.feed_changed());

    let bearer = grant(person, "read write").await;
    let title = format!("watching/titles/{FILM}");
    let paths = [
        (Way::Web, "reading/entries"),
        (Way::Web, entry.as_str()),
        (Way::Web, "reading/imports"),
        (Way::Web, "watching/entries"),
        (Way::Web, "watching/diary"),
        (Way::Web, "watching/stats"),
        (Way::Web, "watching/sharing"),
        (Way::Web, "watching/imports"),
        (Way::Web, title.as_str()),
        (Way::App, "books"),
        (Way::App, "books/990001"),
        (Way::App, "books/counts"),
        (Way::App, "books/stats"),
        (Way::App, "books/statistics"),
        (Way::App, "books/connection"),
        (Way::App, "books/syncs"),
        (Way::App, "books/imports/current"),
        (Way::App, "watching/titles"),
        (Way::App, title.as_str()),
        (Way::App, "watching/counts"),
        (Way::App, "watching/stats"),
        (Way::App, "watching/statistics"),
        (Way::App, "watching/diary"),
        (Way::App, "watching/top-picks"),
        (Way::App, "watching/imports/current"),
    ];
    let tables = [
        "integration_accounts",
        "integration_sync_runs",
        "reading_entries",
        "reading_imports",
        "screen_titles",
        "user_social_settings",
        "watch_entries",
        "watch_logs",
        "watching_imports",
    ];
    reads(person, &auth, &tables, &paths).await;

    let held = hold(&auth, &["watch_entries", "watch_logs"]).await;
    let (shelf, add) = tokio::join!(
        tool(person, &bearer, "list_watch_shelf", json!({})),
        tool(
            person,
            &bearer,
            "log_watch",
            json!({"titleId":FILM,"watchedOn":"2026-03-03","clientRequestId":"busy watch"}),
        ),
    );
    held.rollback().await.unwrap();
    for reply in [shelf, add] {
        assert_eq!(reply["isError"], true, "{reply}");
        let text = reply["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("Nothing was wrong"), "{text}");
    }
    answer_lost(person, &auth, &entry).await;
    imports(person, Way::App, &auth).await;
    imports(friend, Way::Web, &auth).await;
    auth.close().await;
    writer.close().await;
}

pub fn keyed(
    person: &Person<'_>,
    key: Uuid,
    method: Method,
    path: &str,
    sent: Value,
) -> RequestBuilder {
    let mut name = header::HeaderMap::new();
    name.insert("idempotency-key", key.to_string().parse().unwrap());
    person.send(Way::App, method, path, sent).headers(name)
}

/// The changes are saved when only the answer cannot be read. The app's key makes
/// a repeat harmless. The website has none, so there the person looks first.
async fn answer_lost(person: &Person<'_>, auth: &PgPool, entry: &str) {
    let count = async |table: &str| -> usize {
        let owned: Value = sqlx::query_scalar("SELECT sharing_test.owned($1)")
            .bind(person.id)
            .fetch_one(auth)
            .await
            .unwrap();
        owned[table].as_array().unwrap().len()
    };
    let before = (count("watch_logs").await, count("reading_sessions").await);
    let key = Uuid::new_v4();
    let log = || {
        let sent = json!({"id":key,"titleId":FILM,"watchedOn":"2026-03-04"});
        keyed(person, key, Method::POST, "watching/diary", sent)
    };
    let held = hold(auth, &["reading_links", "tmdb_configuration"]).await;
    let web = |path: &str, sent: Value| person.send(Way::Web, Method::POST, path, sent);
    let (app, film, book) = tokio::join!(
        log().send(),
        web(
            "watching/logs",
            json!({"titleId":FILM,"watchedOn":"2026-03-05"})
        )
        .send(),
        web(
            &format!("{entry}/sessions"),
            json!({"startedOn":"2022-01-01","finishedOn":"2022-01-05"})
        )
        .send(),
    );
    held.rollback().await.unwrap();
    come_back(app.unwrap()).await;
    for reply in [film.unwrap(), book.unwrap()] {
        assert_eq!(reply.status(), 503, "{}", reply.url());
        assert!(!reply.headers().contains_key(header::RETRY_AFTER));
        let reply: Value = reply.json().await.unwrap();
        let text = reply["error"].as_str().unwrap();
        assert!(text.contains("may have been saved"), "{text}");
    }
    check(log(), 201).await;
    let after = (count("watch_logs").await, count("reading_sessions").await);
    assert_eq!(after, (before.0 + 2, before.1 + 1));
}

/// Starting an import of films while the database is busy. It can start only once, so
/// the same request again is right, also when only its answer was missing.
async fn imports(person: &Person<'_>, way: Way, auth: &PgPool) {
    let id: Uuid = sqlx::query_scalar("SELECT sharing_test.film_import($1)")
        .bind(person.id)
        .fetch_one(auth)
        .await
        .unwrap();
    let step = match way {
        Way::App => "start",
        Way::Web => "confirm",
    };
    let path = format!("watching/imports/{id}/{step}");
    let start = || person.send(way, Method::POST, &path, Value::Null);
    // How often it was started. It may have ended since.
    let starts = async || {
        let owned: Value = sqlx::query_scalar("SELECT sharing_test.owned($1)")
            .bind(person.id)
            .fetch_one(auth)
            .await
            .unwrap();
        let all = owned["watching_imports"].as_array().unwrap();
        let import = all.iter().find(|i| i["id"] == json!(id)).unwrap();
        (
            import["status"] != "preview",
            import["confirm_generation"].clone(),
        )
    };
    let mut held = auth.begin().await.unwrap();
    sqlx::query("SELECT sharing_test.hold_changes('watching_imports')")
        .execute(&mut *held)
        .await
        .unwrap();
    let reply = start().send().await.unwrap();
    held.rollback().await.unwrap();
    come_back(reply).await;
    assert_eq!(starts().await, (false, json!(0)));
    if matches!(way, Way::App) {
        // Only the app's answer has the whole import.
        let held = hold(auth, &["watching_import_films"]).await;
        let reply = start().send().await.unwrap();
        held.rollback().await.unwrap();
        come_back(reply).await;
        assert_eq!(starts().await, (true, json!(1)));
    }
    let reply = body(start(), 200).await;
    assert_eq!(reply["id"], json!(id));
    assert!(
        reply["status"] == "running" || reply["status"] == "done",
        "{reply}"
    );
    assert_eq!(starts().await, (true, json!(1)));
}
