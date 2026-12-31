use super::*;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
};
use std::{
    env,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

#[tokio::test]
#[ignore = "local PostgreSQL and a restricted fixture login only"]
async fn hevy_export_round_trip() {
    let port = env::var("PROBE_PG_PORT").unwrap().parse::<u16>().unwrap();
    let password = env::var("PROBE_PG_PASSWORD")
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_hevy"
    ))
    .await
    .unwrap();
    let posts = Arc::new(AtomicU32::new(0));
    let counter = posts.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router=Router::new()
   .route("/v1/exercise_templates",get(||async{Json(json!({"exercise_templates":[],"page_count":1}))})
    .post(|Json(v):Json<Value>|async move{
        assert_eq!(v["exercise"]["title"],"Bench");
        Json(json!({"exercise_template":{"id":777}}))
    }))
   .route("/v1/workouts",post(move |h:HeaderMap,Json(v):Json<Value>|async move{
       assert_eq!(h["api-key"],"local");
       let w=&v["workout"];
       assert_eq!(w["is_private"],true);
       assert_eq!(w["start_time"],"2026-01-02T01:00:00.000Z");
       assert_eq!(w["exercises"][0]["exercise_template_id"],"777");
       assert_eq!(w["exercises"][0]["sets"][0]["weight_kg"],10.0);
       counter.fetch_add(1,Ordering::SeqCst);
       StatusCode::BAD_GATEWAY
   }))
   .route("/v1/workouts/events",get(||async{
      Json(json!({"page_count":1,"events":[{"type":"updated","workout":{"id":"accepted","title":"Lift","start_time":"2026-01-02T01:00:00Z","end_time":"2026-01-02T01:15:00Z"}}]}))
   }))
   .route("/v1/workouts/removed",put(||async{StatusCode::NOT_FOUND}));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let fixture = |n: u128| Export {
        client: &client,
        base: &base,
        db: &db,
        activity: Uuid::from_u128(0x40008000000000000000 + n),
        ticket: Uuid::new_v4(),
        row: json!({"user":"h"}),
        secret: "local".into(),
    };
    let mut a = fixture(1);
    a.row = a.step("claim", json!({})).await.unwrap();
    let saved = a.deliver().await.unwrap();
    assert_eq!(saved, "accepted");
    assert_eq!(a.settle(Ok(saved)).await.unwrap(), None);
    assert!(matches!(
        a.step("claim", json!({})).await,
        Err(Failure::Lost)
    ));
    let mut b = fixture(2);
    b.row = b.step("claim", json!({})).await.unwrap();
    // This copy belongs to a different workout. Ignore it even at identical times.
    assert!(matches!(b.deliver().await, Err(Failure::Unknown)));
    assert_eq!(b.settle(Err(Failure::Unknown)).await.unwrap(), Some(30));
    let mut c = fixture(3);
    c.row = c.step("claim", json!({})).await.unwrap();
    assert_eq!(
        c.step("adopt", json!({"remote":"removed"})).await.unwrap(),
        true
    );
    c.row["remote"] = json!("removed");
    assert!(matches!(c.deliver().await, Err(Failure::Lost)));
    assert!(matches!(
        c.step("claim", json!({})).await,
        Err(Failure::Lost)
    ));
    let mut d = fixture(4);
    d.row = d.step("claim", json!({})).await.unwrap();
    assert_eq!(
        d.settle(Err(Failure::Refused(401))).await.unwrap(),
        Some(30)
    );
    assert_eq!(posts.load(Ordering::SeqCst), 2);
    server.abort();
}
