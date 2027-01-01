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
    let count = async || {
        let list = body(person.get(Way::Web, &comments), 200).await;
        list["comments"].as_array().unwrap().len()
    };
    let before = count().await;

    let auth = PgPool::connect(&database("auth", "AUTH_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let writer = PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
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
    assert_eq!(count().await, before);
    for (status, request) in changes() {
        let reply = check(request, status).await;
        let replayed = reply.headers().get("idempotency-replayed");
        assert!(replayed.is_none_or(|v| v != "true"), "{}", reply.url());
    }
    assert_eq!(count().await, before + 2);
    answer_lost(person, &auth, &post).await;
    still_checked(person, &writer).await;
    auth.close().await;
    writer.close().await;
}

/// A picture that another request is checking is not refused for good.
async fn still_checked(person: &Person<'_>, writer: &PgPool) {
    let file = json!({"contentType":"image/png","sizeBytes":113});
    let start = person.send(Way::App, Method::POST, "me/picture-uploads", file);
    let id = body(start, 201).await["id"].clone();
    let claimed: Value =
        sqlx::query_scalar("SELECT public.kamille_api_upload($1,$2,$3::uuid,'claim',$4)")
            .bind(person.id)
            .bind(Uuid::new_v4())
            .bind(id.as_str().unwrap())
            .bind(json!({"etag":"held","contentType":"image/png","sizeBytes":113}))
            .fetch_one(writer)
            .await
            .unwrap();
    assert_eq!(claimed["claimed"], true);
    let set = json!({"uploadId":id,"isPublic":true});
    let reply = body(person.send(Way::App, Method::PUT, "me/picture", set), 409).await;
    assert_eq!(reply["error"]["code"], "in_progress");
    let complete = json!({"fileId":id});
    let complete = person.send(Way::Web, Method::POST, "uploads/complete", complete);
    let reply = body(complete, 409).await;
    assert!(reply["error"].as_str().unwrap().contains("still being"));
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
