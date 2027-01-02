//! Every change of fitness in the app while the database has no free connection. Each area
//! says by itself that the same request can be sent again, so each route is asked.
use super::*;
use crate::public::Limits;
use axum::{
    body::Body,
    http::{Request, header},
};
use kamille_platform::request::AppSession;
use sqlx::postgres::PgPoolOptions;
use std::{collections::BTreeSet, time::Duration};
use tower::ServiceExt;

const ID: &str = "51b3e281-09e9-41e3-bfea-d28358f35e03";

/// What answers something else, and why. One that says it after all has to leave this list.
const OTHERS: [&str; 5] = [
    // They do not say it yet.
    "DELETE /api/v1/fitness/connections/{service}",
    "PUT /api/v1/fitness/connections/{service}",
    "POST /api/v1/fitness/workouts/{id}/refresh",
    // Without the settings of Hevy and of the storage they do not come to the database. The
    // tests in tests/connections ask the first one with them.
    "POST /api/v1/fitness/connections/{service}/sync",
    "POST /api/v1/fitness/photo-uploads",
];

/// The routes with a database where nothing listens, so that the wait for a connection ends
/// without one.
fn app() -> Router {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(20))
        .connect_lazy("postgres://127.0.0.1:1/busy")
        .unwrap();
    routes()
        .with_state(pool.clone())
        .layer(Extension(Writer(Some(pool))))
        .layer(Extension(User { id: "me".into() }))
        .layer(Extension(AppSession::for_tests()))
        .layer(Extension(std::sync::Arc::new(Limits::default())))
}

async fn ask(route: &str, sent: &Value) -> Response {
    let (method, path) = route.split_once(' ').unwrap();
    let path = path.replace("{id}", ID).replace("{service}", "hevy");
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .header("idempotency-key", Uuid::new_v4().to_string())
        .body(Body::from(sent.to_string()))
        .unwrap();
    app().oneshot(request).await.unwrap()
}

/// A body that the route takes, so that the database is asked.
fn body(route: &str) -> Value {
    let (_, area) = route.split_once("/fitness/").unwrap();
    match area {
        "body-check-ins" => json!({"id":ID,"date":"2026-03-01","measurements":
            [{"name":"Weight","kind":"weight","unit":"kg","value":70}]}),
        "connections/{service}" => json!({"apiKey":"invented"}),
        "exercises" | "exercises/{id}" => json!({"id":ID,"name":"Synthetic lift",
            "trackingType":"weight_reps","equipment":null,"instructions":null,
            "primaryMuscles":["lats"],"secondaryMuscles":[]}),
        "live-workout" => json!({"id":ID,"startedAt":"2026-03-01T10:00:00.000Z"}),
        "photo-uploads" => json!({"contentType":"image/png","sizeBytes":1}),
        "preferences" => json!({"defaultRestSeconds":90}),
        "routines" | "routines/{id}" => {
            json!({"id":ID,"name":"Synthetic","notes":null,"exercises":[]})
        }
        _ => json!({"id":ID}),
    }
}

#[tokio::test]
async fn every_change_can_be_sent_again() {
    let all: Value = serde_json::from_str(include_str!("../../../../../routes.json")).unwrap();
    let all = all["v1"].as_object().unwrap().keys();
    let changes: BTreeSet<_> = all
        .map(String::as_str)
        .filter(|route| route.contains(" /api/v1/fitness/") && !route.starts_with("GET "))
        .collect();
    assert_eq!(changes.len(), 26);
    let mut others = BTreeSet::new();
    for route in changes {
        let reply = ask(route, &body(route)).await;
        // A change that went to another crate has to leave this test.
        assert_ne!(reply.status(), StatusCode::NOT_FOUND, "{route}");
        let wait = reply.headers().get(header::RETRY_AFTER).cloned();
        let text = to_bytes(reply.into_body(), 4096).await.unwrap();
        let text = String::from_utf8(text.to_vec()).unwrap();
        let again = text.contains("Nothing was wrong");
        assert_eq!(
            wait.is_some_and(|wait| wait == "5"),
            again,
            "{route}: {text}"
        );
        if !again {
            others.insert(route);
        }
    }
    assert_eq!(others, BTreeSet::from(OTHERS));
}

/// A repeat would be refused too, so the answer names the field and not the database.
#[tokio::test]
async fn a_new_routine_needs_a_new_id() {
    for route in [
        "POST /api/v1/fitness/workouts/{id}/save-as-routine",
        "POST /api/v1/fitness/routines/{id}/duplicate",
    ] {
        let derived = ID.replace("-41e3", "-51e3");
        for (sent, must) in [
            (json!({}), "is required"),
            (json!({"id":null}), "must not be null"),
            (json!({"id":"new"}), "Expected a new UUID"),
            (json!({"id":derived}), "Expected a new UUID"),
        ] {
            let reply = ask(route, &sent).await;
            assert_eq!(reply.status(), StatusCode::UNPROCESSABLE_ENTITY, "{route}");
            let told = to_bytes(reply.into_body(), 4096).await.unwrap();
            let told: Value = serde_json::from_slice(&told).unwrap();
            let issues = json!([{"path":"id","message":must}]);
            assert_eq!(told["error"]["issues"], issues, "{route} {sent}");
        }
    }
}
