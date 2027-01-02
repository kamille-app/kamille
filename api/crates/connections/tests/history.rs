//! What the history of the syncs answers before a database does.
use axum::{
    Extension,
    body::{Body, to_bytes},
    extract::Request,
    http::header,
    response::Response,
};
use kamille_connections::{app_routes, web_routes};
use kamille_platform::request::AppSession;
use kamille_shared::auth::User;
use serde_json::Value;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;
use tower::ServiceExt;

async fn send(pool: PgPool, path: &str) -> Response {
    let app = web_routes()
        .merge(app_routes())
        .layer(Extension(User { id: "owner".into() }))
        .layer(Extension(AppSession::for_tests()))
        .with_state(pool);
    let request = Request::builder().uri(format!("/api/{path}"));
    let request = request.body(Body::empty()).unwrap();
    app.oneshot(request).await.unwrap()
}

#[tokio::test]
async fn wrong_questions_need_no_database() {
    let long = format!("v1/books/syncs?cursor={}", "A".repeat(84));
    for (path, field) in [
        ("v1/connections/syncs?cursor=bad", "cursor"),
        ("v1/books/syncs?include=unknown", "include"),
        (&long, "cursor"),
        ("v1/fitness/connections/hevy/syncs?limit=0", "limit"),
    ] {
        // A closed pool catches accidental reads.
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let reply = send(pool, path).await;
        assert_eq!(reply.status(), 422, "{path}");
        let body = to_bytes(reply.into_body(), 4096).await.unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"]["issues"][0]["path"], field, "{path}");
    }
}

#[tokio::test]
async fn only_the_syncs_of_books_say_that_the_database_is_busy() {
    for (path, status, after) in [
        ("integrations/sync-history", 500, None),
        ("v1/connections/syncs", 500, None),
        ("v1/fitness/connections/hevy/syncs", 500, None),
        ("v1/books/syncs", 503, Some("5")),
    ] {
        // Nothing listens there, so the wait for a connection ends without one.
        let pool = PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(50))
            .connect_lazy("postgres://127.0.0.1:1/busy")
            .unwrap();
        let reply = send(pool, path).await;
        assert_eq!(reply.status(), status, "{path}");
        let found = reply.headers().get(header::RETRY_AFTER);
        assert_eq!(found.map(|v| v.to_str().unwrap()), after, "{path}");
    }
}
