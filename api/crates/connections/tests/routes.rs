//! What the routes of the connections answer before a database does.
use axum::{
    Extension,
    body::{Body, to_bytes},
    extract::Request,
    http::header,
    response::Response,
};
use kamille_connections::{Asked, app_routes, web_routes};
use kamille_platform::request::{AppSession, Writer};
use kamille_shared::auth::User;
use serde_json::Value;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;
use tower::ServiceExt;

/// None of these tests comes to a connection that needs them.
const NOBODY: Asked = Asked {
    erased_with_strava: |_, _| unreachable!(),
    next_sync_of_spotify: |_, _| unreachable!(),
};

async fn send(pool: PgPool, path: &str) -> Response {
    send_with(Some(pool.clone()), pool, path).await
}

async fn send_with(writer: Option<PgPool>, pool: PgPool, path: &str) -> Response {
    let app = web_routes()
        .merge(app_routes(NOBODY))
        .layer(Extension(Writer(writer)))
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
        ("integrations/accounts", 500, None),
        ("integrations/providers", 500, None),
        ("integrations/github/sharing", 500, None),
        ("v1/connections", 500, None),
        ("v1/fitness/connections", 500, None),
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

#[tokio::test]
async fn the_app_gets_no_connections_while_nothing_can_be_saved() {
    for path in ["v1/connections", "v1/fitness/connections"] {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let reply = send_with(None, pool, path).await;
        assert_eq!(reply.status(), 503, "{path}");
    }
}
