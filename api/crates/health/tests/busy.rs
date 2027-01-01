//! Every route says that a busy database is nobody's fault, and that the same
//! request can be sent again.
use axum::{
    Extension,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use kamille_health::{app_routes, web_routes};
use kamille_platform::{
    limits::Limits,
    request::{AppSession, Writer},
};
use kamille_shared::auth::User;
use sqlx::postgres::PgPoolOptions;
use std::{sync::Arc, time::Duration};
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
        .layer(Extension(User { id: "me".into() }))
        .layer(Extension(AppSession::for_tests()))
        .layer(Extension(Arc::new(Limits::default())));
    let place = r#"{"name":"Oslo","latitude":59.9,"longitude":10.7}"#;
    let saved = format!(r#"{{"place":{place}}}"#);
    let (writer, none) = (Writer(Some(pool)), Writer(None));
    // The search for a place needs no database, so it is not here.
    for (method, path, body, writer) in [
        ("GET", "/api/settings/weather", "", &writer),
        ("PUT", "/api/settings/weather", &*saved, &writer),
        (
            "PUT",
            "/api/settings/weather",
            r#"{"temperatureUnit":"f"}"#,
            &writer,
        ),
        ("DELETE", "/api/settings/weather", "", &writer),
        (
            "GET",
            "/api/weather?start=2026-05-01&end=2026-05-07",
            "",
            &writer,
        ),
        // Without a writer, only the days that are stored are read.
        (
            "GET",
            "/api/weather?start=2026-05-01&end=2026-05-07",
            "",
            &none,
        ),
        ("PUT", "/api/v1/settings/weather/place", place, &writer),
        ("DELETE", "/api/v1/settings/weather/place", "", &writer),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .header("idempotency-key", "a1440000-0000-4000-8000-000000000001")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let router = router.clone().layer(Extension(writer.clone()));
        let response = router.oneshot(request).await.unwrap();
        let route = format!("{method} {path}");
        assert_eq!(
            response.status(),
            StatusCode::SERVICE_UNAVAILABLE,
            "{route}"
        );
        assert_eq!(response.headers()[header::RETRY_AFTER], "5", "{route}");
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(text.contains("Nothing was wrong"), "{route}: {text}");
    }
}
