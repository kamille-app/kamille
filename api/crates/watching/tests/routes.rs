//! What the routes answer without a database: to wrong input, and while the database is busy.
use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use kamille_platform::request::AppSession;
use kamille_shared::auth::User;
use kamille_watching::{app_routes, web_routes};
use serde_json::{Map, Value};
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;
use tower::ServiceExt;

/// The routes with a database where nothing listens, so that the wait for a connection ends
/// without one.
fn busy() -> Router {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(50))
        .connect_lazy("postgres://127.0.0.1:1/busy")
        .unwrap();
    web_routes()
        .merge(app_routes())
        .with_state(pool)
        .layer(Extension(User { id: "me".into() }))
        .layer(Extension(AppSession::for_tests()))
}

async fn ask(router: &Router, method: &str, path: &str) -> (StatusCode, bool, String) {
    let request = Request::builder().method(method).uri(path);
    let request = request.body(Body::empty()).unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let again = response.headers().get(header::RETRY_AFTER);
    let again = again.is_some_and(|seconds| seconds == "5");
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    (status, again, String::from_utf8(body.to_vec()).unwrap())
}

/// Every route that is here. The others with these addresses are still in `api/server`.
const ROUTES: [&str; 7] = [
    "GET /api/v1/watching/counts",
    "GET /api/v1/watching/diary",
    "GET /api/v1/watching/diary/{id}",
    "GET /api/v1/watching/statistics",
    "GET /api/v1/watching/stats",
    "GET /api/watching/sharing",
    "GET /api/watching/stats",
];

#[tokio::test]
async fn every_route_says_that_it_can_be_tried_again() {
    let router = busy();
    let routes = include_str!("../../../routes.json");
    let routes: Map<String, Value> = serde_json::from_str(routes).unwrap();
    let routes = ["web", "v1"].map(|group| routes[group].as_object().unwrap().keys());
    let mut answered = vec![];
    for route in routes.into_iter().flatten() {
        let (method, path) = route.split_once(' ').unwrap();
        let id = "fd100000-0000-4000-8000-000000000001";
        let (status, again, text) = ask(&router, method, &path.replace("{id}", id)).await;
        if matches!(
            status,
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
        ) {
            continue;
        }
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{route}: {text}");
        assert!(
            again && text.contains("Nothing was wrong"),
            "{route}: {text}"
        );
        answered.push(route.as_str());
    }
    answered.sort_unstable();
    assert_eq!(answered, ROUTES);
}

/// Nobody has to wait for the database to hear that.
#[tokio::test]
async fn wrong_input_is_refused_before_the_database_is_asked() {
    let router = busy();
    for (path, field) in [
        ("stats?year=1899", "year"),
        ("statistics?interval=hour", "interval"),
        ("diary?from=2026-02-29", "from"),
    ] {
        let (status, _, text) = ask(&router, "GET", &format!("/api/v1/watching/{path}")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
        let body: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(body["error"]["issues"][0]["path"], field);
    }
    let (status, _, text) = ask(&router, "GET", "/api/v1/watching/diary/bad").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(text.contains("Diary entry not found."));
}
