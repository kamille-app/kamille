//! Every route says that a busy database is nobody's fault, and that the same
//! request can be sent again.
use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use kamille_health::{app_routes, web_routes};
use kamille_platform::{
    limits::Limits,
    request::{AppSession, Writer},
};
use kamille_shared::auth::User;
use serde_json::{Map, Value};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{sync::Arc, time::Duration};
use tower::ServiceExt;

/// The routes with a database where nothing listens, so that the wait for a connection ends
/// without one.
fn busy() -> (Router, PgPool) {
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
    (router, pool)
}

fn request(method: &str, path: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .header("idempotency-key", "a1440000-0000-4000-8000-000000000001")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

/// A repeat would be refused too, so it does not say that one can help.
#[tokio::test]
async fn a_wrong_place_is_wrong_also_when_the_database_is_busy() {
    let (router, pool) = busy();
    let router = router.layer(Extension(Writer(Some(pool))));
    let wrong = r#"{"place":{"name":"Oslo","latitude":91,"longitude":10.7}}"#;
    let request = request("PUT", "/api/settings/weather", wrong);
    let response = router.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(!response.headers().contains_key(header::RETRY_AFTER));
}

/// A batch has one answer more, which needs a real database: 500 when saving it took too long.
/// The test of `outbound/phone` and that of the handler show it.
const PHONE: [&str; 6] = [
    "GET /api/integrations/apple-health",
    "DELETE /api/integrations/apple-health",
    "GET /api/v1/apple-health",
    "PUT /api/v1/apple-health",
    "DELETE /api/v1/apple-health",
    "POST /api/v1/apple-health/batches",
];

#[tokio::test]
async fn every_route_says_that_it_can_be_tried_again() {
    let (router, pool) = busy();
    let place = r#"{"name":"Oslo","latitude":59.9,"longitude":10.7}"#;
    let saved = format!(r#"{{"place":{place}}}"#);
    let batch = r#"{"connectionId":"a1440000-0000-4000-8000-000000000002","samples":[],"deleted":[],"sources":[]}"#;
    let press = r#"{"action":"log","requestId":"a1440000-0000-4000-8000-000000000003"}"#;
    let (writer, none) = (Writer(Some(pool)), Writer(None));
    let routes = include_str!("../../../routes.json");
    let routes: Map<String, Value> = serde_json::from_str(routes).unwrap();
    let routes = ["web", "v1"].map(|group| routes[group].as_object().unwrap().keys());
    let routes = routes.into_iter().flatten().map(|route| {
        let body = match route.as_str() {
            "PUT /api/settings/weather" => &saved,
            "PUT /api/v1/settings/weather/place" => place,
            "POST /api/v1/apple-health/batches" => batch,
            "POST /api/training-week" => press,
            _ => "{}",
        };
        (route.as_str(), body, &writer)
    });
    let more = [
        (
            "PUT /api/settings/weather",
            r#"{"temperatureUnit":"f"}"#,
            &writer,
        ),
        // Without a writer, only the days that are stored are read.
        ("GET /api/weather", "{}", &none),
    ];
    let mut answered = vec![];
    for (route, body, writer) in routes.chain(more) {
        // The search for a place needs no database.
        if route.ends_with("/weather/places") {
            continue;
        }
        let (method, path) = route.split_once(' ').unwrap();
        let path = path.replace("{date}", "2026-05-01");
        let path = format!("{path}?start=2026-05-01&end=2026-05-07");
        let router = router.clone().layer(Extension(writer.clone()));
        let response = router.oneshot(request(method, &path, body)).await.unwrap();
        // The server has the GET of an address of which this crate has the POST.
        if route == "GET /api/training-week" {
            assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
            continue;
        }
        // The routes of the server and of the other crates.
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
        answered.push(route);
    }
    // Those of the phone one by one. A new one has to be named here, with a body that it takes.
    let phone: Vec<_> = answered
        .iter()
        .filter(|route| route.contains("/apple-health"))
        .collect();
    assert_eq!(phone.len(), PHONE.len(), "{phone:#?}");
    for route in PHONE {
        assert!(answered.contains(&route), "{route}");
    }
    // Four of the weather on the website, two in the app, the two above, the private log, and
    // the WHOOP days: one on the website and three in the app.
    assert!(answered.len() >= PHONE.len() + 13, "{answered:#?}");
}
