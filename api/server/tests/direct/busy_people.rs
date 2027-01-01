use super::{
    check, database,
    direct_busy::{come_back, waiting},
    direct_sharing::{Person, Way, body},
};
use reqwest::{Method, RequestBuilder, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// What the changes below write to. Reading these tables still works.
const TABLES: [&str; 13] = [
    "activities",
    "activity_comments",
    "activity_likes",
    "follow_requests",
    "notifications",
    "push_devices",
    "storage_files",
    "user",
    "user_blocks",
    "user_preferences",
    "user_reports",
    "user_social_settings",
    "follows",
];

/// Changes of social pages, notifications, the account and uploads while the
/// database is busy. Five of them wait for a lock and take all connections for
/// changes, so that the next five do not even get one. Each is in both places
/// once.
pub async fn run(person: &Person<'_>) {
    let keys: [Uuid; 7] = std::array::from_fn(|_| Uuid::new_v4());
    let post = format!("workout:{}", person.workout(1));
    let app = |key: usize, method: Method, path: &str, sent: Value| {
        let mut name = header::HeaderMap::new();
        name.insert("idempotency-key", keys[key].to_string().parse().unwrap());
        person.send(Way::App, method, path, sent).headers(name)
    };
    let web = |method: Method, path: &str, sent: Value| person.send(Way::Web, method, path, sent);
    let file =
        json!({"category":"general","filename":"a.png","sizeBytes":113,"contentType":"image/png"});
    let walk = json!({"id":keys[0],"sport":"walk","title":"Busy walk",
        "startTime":"2026-03-04T08:00:00Z","durationSec":600});
    let about = json!({"target":{"type":"person","userId":"sharing-owner"},
        "reason":"spam","note":null,"alsoBlock":false});
    let comments = format!("activities/{}/comments", person.workout(1));
    // What each is, when it works, and how it is sent.
    let changes = || -> [(u16, RequestBuilder); 15] {
        [
            (
                200,
                app(1, Method::PUT, &format!("posts/{post}/like"), Value::Null),
            ),
            (200, web(Method::POST, &comments, json!({"body":"Busy"}))),
            (200, app(2, Method::PATCH, "me", json!({"bio":"Busy"}))),
            (
                200,
                web(Method::POST, "notifications/read", json!({"all":true})),
            ),
            (200, web(Method::POST, "uploads/presign", file.clone())),
            (
                200,
                web(
                    Method::POST,
                    "social/friends",
                    json!({"userId":"sharing-friend"}),
                ),
            ),
            (200, web(Method::POST, "social/reports", about.clone())),
            (
                201,
                app(
                    3,
                    Method::POST,
                    "me/picture-uploads",
                    json!({"contentType":"image/png","sizeBytes":113}),
                ),
            ),
            (
                200,
                web(
                    Method::PUT,
                    "settings/timezone",
                    json!({"timeZone":"Europe/Oslo"}),
                ),
            ),
            (201, web(Method::POST, "activities/create", walk.clone())),
            (
                201,
                app(
                    4,
                    Method::POST,
                    &format!("posts/{post}/comments"),
                    json!({"id":keys[4],"body":"Busy in the app"}),
                ),
            ),
            (
                200,
                app(5, Method::PUT, "blocked-people/sharing-owner", Value::Null),
            ),
            (
                200,
                app(
                    6,
                    Method::PUT,
                    "push/device",
                    json!({"token":"43".repeat(32),"environment":"development"}),
                ),
            ),
            (
                200,
                web(Method::POST, "profile/update", json!({"firstName":"Busy"})),
            ),
            (
                200,
                web(
                    Method::POST,
                    "settings/social",
                    json!({"profile_visibility":"private","bio":"Busy"}),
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
    let owned = async || {
        sqlx::query_scalar::<_, Value>("SELECT sharing_test.owned($1)")
            .bind(person.id)
            .fetch_one(&auth)
            .await
            .unwrap()
    };
    let before = owned().await;
    for turn in 0..3 {
        let mut held = auth.begin().await.unwrap();
        for table in TABLES {
            sqlx::query("SELECT sharing_test.hold_changes($1)")
                .bind(table)
                .execute(&mut *held)
                .await
                .unwrap();
        }
        let mut requests: Vec<_> = changes().into_iter().map(|(_, r)| r).collect();
        requests.rotate_left(turn * 5);
        requests.truncate(10);
        let mut replies = Vec::new();
        for (n, request) in requests.into_iter().enumerate() {
            replies.push(tokio::spawn(async { request.send().await.unwrap() }));
            if n == 4 {
                waiting(&writer, 5, &replies[0]).await;
            }
        }
        for reply in replies {
            come_back(reply.await.unwrap()).await;
        }
        held.rollback().await.unwrap();
    }

    // The same requests work afterwards, and none of them was saved before.
    assert!(owned().await == before, "something was saved");
    for (status, request) in changes() {
        let reply = check(request, status).await;
        let replayed = reply.headers().get("idempotency-replayed");
        assert!(replayed.is_none_or(|v| v != "true"), "{}", reply.url());
    }
    let after = owned().await;
    for (table, more) in [
        ("activities", 1),
        ("activity_comments", 2),
        ("activity_likes", 1),
        ("follow_requests", 1),
        ("push_devices", 1),
        ("storage_files", 2),
        ("user_blocks", 1),
        ("user_reports", 1),
    ] {
        let rows = |owned: &Value| owned[table].as_array().unwrap().len();
        assert_eq!(rows(&after), rows(&before) + more, "{table}");
    }
    reads(person, &auth).await;
    answer_lost(person, &auth, &post).await;
    still_checked(person, &auth, &writer).await;
    auth.close().await;
    writer.close().await;
}

/// A read saves nothing, so it always says that it can be sent again.
async fn reads(person: &Person<'_>, auth: &PgPool) {
    let mut held = auth.begin().await.unwrap();
    for table in [
        "follows",
        "notifications",
        "storage_files",
        "user_preferences",
        "user_social_settings",
    ] {
        sqlx::query("SELECT sharing_test.hold($1)")
            .bind(table)
            .execute(&mut *held)
            .await
            .unwrap();
    }
    let profile = format!("social/profile/{}", person.id);
    let paths = [
        (Way::Web, "feed"),
        (Way::Web, &profile),
        (Way::Web, "social/friends"),
        (Way::Web, "notifications"),
        (Way::Web, "notifications/unread-count"),
        (Way::Web, "settings/social"),
        (Way::Web, "settings/notifications"),
        (Way::Web, "account/storage"),
        (Way::App, "feed?timeZone=UTC"),
        (Way::App, "friends"),
        (Way::App, "me"),
        (Way::App, "settings"),
        (Way::App, "notifications"),
        (Way::App, "notifications/unread-count"),
    ];
    let mut wrong = vec![];
    for some in paths.chunks(4) {
        let sent = some.iter().map(|(way, path)| {
            let request = person.get(*way, path);
            tokio::spawn(async { request.send().await.unwrap() })
        });
        for reply in sent.collect::<Vec<_>>() {
            let reply = reply.await.unwrap();
            if reply.status() == 503 && reply.headers().contains_key(header::RETRY_AFTER) {
                come_back(reply).await;
            } else {
                wrong.push(format!("{} {}", reply.status(), reply.url()));
            }
        }
    }
    held.rollback().await.unwrap();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A picture or photo that another request is checking is not refused, and the
/// app is not told to start again. That also goes for a check that ended without
/// letting go of it, which the next one takes over after two minutes.
async fn still_checked(person: &Person<'_>, auth: &PgPool, writer: &PgPool) {
    let start = async |path: &str| {
        let file = json!({"contentType":"image/png","sizeBytes":113});
        let reply = body(person.send(Way::App, Method::POST, path, file), 201).await;
        reply["id"].as_str().unwrap().parse::<Uuid>().unwrap()
    };
    let claim = async |id: Uuid| {
        let claimed: Value =
            sqlx::query_scalar("SELECT public.kamille_api_upload($1,$2,$3,'claim',$4)")
                .bind(person.id)
                .bind(Uuid::new_v4())
                .bind(id)
                .bind(json!({"etag":"held","contentType":"image/png","sizeBytes":113}))
                .fetch_one(writer)
                .await
                .unwrap();
        assert_eq!(claimed["claimed"], true);
    };
    let age = async |id: Uuid, by: &str| {
        sqlx::query("SELECT sharing_test.age_upload($1,$2::text::interval)")
            .bind(id)
            .bind(by)
            .execute(auth)
            .await
            .unwrap();
    };
    let code = async |request: RequestBuilder, status: u16| {
        let reply = check(request, status).await;
        assert!(!reply.headers().contains_key(header::RETRY_AFTER));
        reply.json::<Value>().await.unwrap()["error"]["code"].clone()
    };

    let id = start("me/picture-uploads").await;
    claim(id).await;
    let set = json!({"uploadId":id,"isPublic":true});
    let set = person.send(Way::App, Method::PUT, "me/picture", set);
    assert_eq!(code(set, 409).await, "in_progress");
    let complete = json!({"fileId":id});
    let complete = person.send(Way::Web, Method::POST, "uploads/complete", complete);
    let reply = body(complete, 409).await;
    assert!(reply["error"].as_str().unwrap().contains("still being"));

    let complete = |id: Uuid| {
        let path = format!("fitness/photo-uploads/{id}/complete");
        person.send(Way::App, Method::POST, &path, Value::Null)
    };
    let id = start("fitness/photo-uploads").await;
    claim(id).await;
    assert_eq!(code(complete(id), 409).await, "in_progress");
    age(id, "3 minutes").await;
    // It is checked again. There is no storage here, so that cannot end well.
    assert_eq!(code(complete(id), 503).await, "unavailable");
    let late = start("fitness/photo-uploads").await;
    age(late, "2 hours").await;
    assert_eq!(code(complete(late), 409).await, "upload_expired");
}

/// The comment may be saved when its author's picture cannot be read. With the
/// same key it is still only saved once.
async fn answer_lost(person: &Person<'_>, auth: &PgPool, post: &str) {
    let (key, path) = (Uuid::new_v4(), format!("posts/{post}/comments"));
    let mut name = header::HeaderMap::new();
    name.insert("idempotency-key", key.to_string().parse().unwrap());
    let comment = || {
        let sent = json!({"id":key,"body":"Only once"});
        let request = person.send(Way::App, Method::POST, &path, sent);
        request.headers(name.clone())
    };
    let mut held = auth.begin().await.unwrap();
    sqlx::query("SELECT sharing_test.hold('profile_pictures')")
        .execute(&mut *held)
        .await
        .unwrap();
    come_back(comment().send().await.unwrap()).await;
    held.rollback().await.unwrap();
    check(comment(), 201).await;
    let list = body(person.get(Way::App, &path), 200).await;
    let same = |c: &&Value| c["body"] == "Only once";
    assert_eq!(
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(same)
            .count(),
        1
    );
}
