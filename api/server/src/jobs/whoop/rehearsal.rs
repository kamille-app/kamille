use super::*;
use axum::{
    Json, Router,
    extract::Query,
    http::{HeaderMap, StatusCode},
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
async fn whoop_round_trip() {
    let port = env::var("PROBE_PG_PORT").unwrap().parse::<u16>().unwrap();
    let password = env::var("PROBE_PG_PASSWORD")
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_whoop"
    ))
    .await
    .unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let requests = count.clone();
    let app=Router::new()
 .route("/oauth/oauth2/token",post(move |form:axum::Form<HashMap<String,String>>|async move{
 assert_eq!(form["refresh_token"],"fixture-refresh");
 assert_eq!(form["scope"],"offline");
 assert_eq!(requests.fetch_add(1,Ordering::SeqCst),0);
 Json(json!({"access_token":"access","refresh_token":"second","expires_in":7200}))
 }))
 .route("/developer/v2/cycle",get(|headers:HeaderMap,Query(args):Query<HashMap<String,String>>|async move{
 assert_eq!(headers["authorization"],"Bearer access");
 assert_eq!(args["limit"],"25");
 if args.contains_key("nextToken"){return Json(json!({"records":[]}))}
 Json(json!({"records":[{"id":1,"start":"2026-12-28T02:00:00Z","timezone_offset":"-05:00","score_state":"SCORED","score":{"strain":11.2345}}],"next_token":"two"}))
 }))
 .route("/developer/v2/activity/sleep",get(||async{Json(json!({"records":[{"cycle_id":1,"id":"s","start":"2026-12-28T03:00:00Z","end":"2026-12-28T11:00:00Z","score_state":"SCORED"}]}))}))
 .route("/developer/v2/recovery",get(||async{Json(json!({"records":[{"cycle_id":1,"sleep_id":"s","score_state":"SCORED","score":{"recovery_score":78}}]}))}))
 .route("/developer/v2/activity/workout",get(||async{Json(json!({"records":[{"id":"workout","start":"2026-12-28T14:00:00Z","score_state":"SCORED","sport_name":"strength"}]}))}))
 .route("/developer/v2/user/measurement/body",get(||async{StatusCode::NOT_FOUND}));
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
        let stats = run(&db, &api, RUN).await.unwrap();
        assert_eq!(stats["synced"], 1, "{stats}");
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
    server.abort();
}
