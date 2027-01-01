//! Every route says that a busy database is nobody's fault, and that the same
//! request can be sent again.
use super::{app::app_routes, web::web_routes};
use axum::{
    Extension,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use kamille_platform::request::{AppSession, Writer};
use kamille_shared::auth::User;
use serde_json::{Map, Value};
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;
use tower::ServiceExt;

#[tokio::test]
async fn every_route_says_that_it_can_be_tried_again() {
    // Nothing listens there, so the wait for a connection ends without one.
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(50))
        .connect_lazy("postgres://127.0.0.1:1/busy")
        .unwrap();
    let router = web_routes()
        .merge(app_routes())
        .with_state(pool.clone())
        .layer(Extension(Writer(Some(pool))))
        .layer(Extension(User { id: "me".into() }))
        .layer(Extension(AppSession::for_tests()));
    let routes = include_str!("../../../../routes.json");
    let routes: Map<String, Value> = serde_json::from_str(routes).unwrap();
    let routes = ["web", "v1"].map(|group| routes[group].as_object().unwrap().keys());
    let mut answered = 0;
    for route in routes.into_iter().flatten() {
        let (method, path) = route.split_once(' ').unwrap();
        if !path.contains("/music/") && !path.contains("/integrations/spotify/") {
            continue;
        }
        let path = path
            .split('/')
            .map(|part| if part.starts_with('{') { "List" } else { part });
        let path = path.collect::<Vec<_>>().join("/");
        let (query, body) = match method {
            "GET" => ("?q=song", ""),
            "POST" => ("", r#"{"enabled":true}"#),
            _ => ("", r#"{"sharesPlaylists":true}"#),
        };
        let request = Request::builder()
            .method(method)
            .uri(format!("{path}{query}"))
            .header("content-type", "application/json")
            .header("idempotency-key", "a1440000-0000-4000-8000-000000000001")
            .body(Body::from(body))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        // Connecting and syncing belong to the server.
        if response.status() == StatusCode::NOT_FOUND {
            continue;
        }
        assert_eq!(
            response.status(),
            StatusCode::SERVICE_UNAVAILABLE,
            "{route}"
        );
        assert_eq!(response.headers()[header::RETRY_AFTER], "5", "{route}");
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(text.contains("Nothing was wrong"), "{route}: {text}");
        answered += 1;
    }
    // Six of the website and eight of the app.
    assert!(answered >= 14, "{answered}");
}
