use super::*;
use axum::{
    Json, Router,
    extract::Query,
    http::HeaderMap,
    routing::{get, post},
};
use std::{
    collections::HashMap,
    env,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[tokio::test]
#[ignore = "isolated worker database and loopback provider only"]
async fn strava_round_trip() {
    let port = env::var("PROBE_PG_PORT").unwrap().parse::<u16>().unwrap();
    let password = env::var("PROBE_PG_PASSWORD")
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_strava"
    ))
    .await
    .unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let requests = count.clone();
    let app = Router::new()
        .route(
            "/oauth/token",
            post(
                move |form: axum::Form<HashMap<String, String>>| async move {
                    assert_eq!(form["refresh_token"], "fixture-refresh");
                    assert_eq!(requests.fetch_add(1, Ordering::SeqCst), 0);
                    Json(
                        json!({"access_token":"access","refresh_token":"second","expires_in":7200}),
                    )
                },
            ),
        )
        .route(
            "/api/v3/athlete/activities",
            get(
                |headers: HeaderMap, Query(args): Query<HashMap<String, String>>| async move {
                    assert_eq!(headers["authorization"], "Bearer access");
                    assert_eq!(args["per_page"], "100");
                    assert_ne!(args.contains_key("after"), args.contains_key("before"));
                    Json(if args["page"] == "1" {
                        json!([workout()])
                    } else {
                        json!([])
                    })
                },
            ),
        )
        .route("/api/v3/activities/19", get(|| async { Json(workout()) }))
        .route(
            "/api/v3/activities/19/streams",
            get(|| async { Json(json!({"altitude":{"data":[100,90]}})) }),
        )
        .route(
            "/api/v3/activities/19/photos",
            get(|| async {
                Json(json!([{"unique_id":"image","urls":{"2048":"https://example.invalid/file"}}]))
            }),
        )
        .route(
            "/api/v3/activities/19/comments",
            get(|| async { Json(json!([{"id":45,"text":"comment"}])) }),
        )
        .route(
            "/api/v3/activities/19/kudos",
            get(|| async { Json(json!([{"firstname":"Fixture"}])) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = Provider {
        client: Client::builder().no_proxy().build().unwrap(),
        base: format!("http://{}", listener.local_addr().unwrap()),
        id: "test".into(),
        secret: "test".into(),
        key: Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap(),
    };
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for _ in 0..2 {
        let stats = run(&db, &Fixture, &api).await.unwrap();
        assert_eq!(stats["synced"], 1, "{stats}");
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
    server.abort();
}
fn workout() -> Value {
    json!({"id":19,"name":"Trail","start_date":"2026-11-01T11:45:00Z","elapsed_time":3600,"type":"Hike","sport_type":"Hike","map":{"summary_polyline":"example"},"visibility":"only_me","private":true,"total_photo_count":1,"comment_count":1,"kudos_count":1})
}
struct Fixture;
impl Store for Fixture {
    fn bucket(&self) -> Option<String> {
        Some("test".into())
    }
    async fn cover(&self, url: &str) -> Option<(Value, Vec<u8>)> {
        assert_eq!(url, "https://example.invalid/file");
        Some((
            json!({"mime":"image/jpeg","size":3,"bucket":"test","region":"test","httpBase":"https://example.invalid/"}),
            vec![1, 2, 3],
        ))
    }
    async fn upload_cover(&self, key: &str, _: &str, _: Vec<u8>) -> Option<Value> {
        assert!(key.starts_with("users/strava/integration/"));
        Some(json!({"medium":11}))
    }
    async fn erase(&self, _: &str) -> bool {
        unreachable!()
    }
    async fn copy(
        &self,
        _: &str,
        _: &str,
    ) -> std::result::Result<kamille_platform::files::Copies, kamille_platform::files::MoveFailure>
    {
        unreachable!()
    }
}
