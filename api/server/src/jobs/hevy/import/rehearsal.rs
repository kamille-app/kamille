use super::*;
use axum::{
    Json, Router,
    extract::Query,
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
async fn hevy_import_round_trip() {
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
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let writes = Arc::new(AtomicU32::new(0));
    let recorded = writes.clone();
    let app=Router::new()
 .route("/v1/workouts",get(|h:HeaderMap,Query(q):Query<std::collections::HashMap<String,String>>|async move{
 assert_eq!(h["api-key"],"local");assert_eq!(q["pageSize"],"10");
 let page=q["page"].parse::<u64>().unwrap();
 Json(json!({"page_count":2,"page":page,"workouts":[{"id":format!("import-{page}"),"title":"Train","start_time":format!("2026-02-0{}T00:00:00Z",3-page),"end_time":format!("2026-02-0{}T01:00:00Z",3-page),"exercises":[]}]}))
 }))
 .route("/v1/routines",get(||async{Json(json!({"page_count":0,"routines":[]}))}))
 .route("/v1/routine_folders",get(||async{StatusCode::FORBIDDEN}))
 .route("/v1/exercise_templates",get(||async{Json(json!({"page_count":1,"exercise_templates":[{"id":"abc","title":"Squat (Barbell)","type":"weight_reps","primary_muscle_group":"quads"}]}))}))
 .route("/v1/body_measurements",get(||async{Json(json!({"page_count":1,"body_measurements":[{"date":"2026-03-02","weight_kg":70}]}))})
 .merge(post(|Json(v):Json<Value>|async move{assert_eq!(v,json!({"date":"2026-03-03","chest_cm":90.0}));StatusCode::CONFLICT})))
 .route("/v1/body_measurements/2026-03-03",get(||async{Json(json!({"date":"2026-03-03","neck_cm":37,"ignored":"never send"}))})
 .merge(put(move|Json(v):Json<Value>|async move{assert_eq!(v,json!({"chest_cm":90.0,"neck_cm":37.0}));recorded.fetch_add(1,Ordering::SeqCst);StatusCode::NO_CONTENT})));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let ticket: Value = sqlx::query_scalar("SELECT public.kamille_worker_hevy_request()")
        .fetch_one(&db)
        .await
        .unwrap();
    let account = serde_json::from_value(ticket["account"].clone()).unwrap();
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .build()
        .unwrap();
    let sync = Sync {
        db: &db,
        client: &client,
        base: &base,
        secret: "local".into(),
        account,
        grant: ticket["grant"].clone(),
        manual: true,
    };
    assert!(matches!(
        action(&db, account, "start", &json!({})).await,
        Err(Failure::Lost)
    ));
    sync.run().await.unwrap();
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    assert!(matches!(
        sync.step("check", &Value::Null).await,
        Err(Failure::Lost)
    ));
    server.abort();
}
