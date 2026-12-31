use super::*;
use axum::{
    Form, Json, Router,
    http::StatusCode,
    routing::{get, post},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_round_trip() {
    let port = std::env::var("PROBE_PG_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let password = std::env::var("PROBE_PG_PASSWORD").unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_todoist"
    ))
    .await
    .unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let out = log.clone();
    let sync = post(move |Form(form): Form<HashMap<String, String>>| {
        let out = out.clone();
        async move {
            if let Some(cmd) = form.get("commands") {
                let batch: Value = serde_json::from_str(cmd).unwrap();
                assert_eq!(batch[0]["type"], "project_add");
                let mut sent = out.lock().unwrap();
                sent.push(batch.clone());
                if sent.len() == 1 {
                    return Err(StatusCode::BAD_GATEWAY);
                }
                assert_eq!(sent[0], batch);
                return Ok(Json(
                    json!({"sync_status":{text(&batch[0]["uuid"]).unwrap():"ok"},"temp_id_mapping":{text(&batch[0]["temp_id"]).unwrap():"rp"}}),
                ));
            }
            if form["sync_token"] == "*" {
                return Ok(Json(
                    json!({"sync_token":"after","full_sync":true,"user":{"id":300},"projects":[{"id":"in","inbox_project":true,"name":"Inbox"}],
 "sections":[],"labels":[],"items":[{"id":"t","content":"item","project_id":"in","due":{"date":"2026-12-01T17:30:00Z","timezone":"America/New_York"}}],
 "filters":[],"notes":[{"id":"n","item_id":"t","content":"note"}],"view_options":[{"view_type":"today","sorted_by":"priority","sort_order":"desc"}]}),
                ));
            }
            assert_eq!(form["sync_token"], "after");
            Ok(Json(json!({"sync_token":"next","full_sync":false})))
        }
    });
    let app = Router::new().route("/api/v1/sync", sync).route(
        "/api/v1/tasks/completed/stats",
        get(|| async { Json(json!({"karma":500,"goals":{"weekly_goal":12}})) }),
    );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let service = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    for n in 0..2 {
        let g = start(&db, "td-sync", "scheduled").await.unwrap().unwrap();
        assert_eq!(g["cursor"]["pendingPush"].is_object(), n == 1);
        let mut run = Run::new(&db, "td-sync", g).unwrap();
        run.http.fixture(url.clone());
        let result = run.execute("scheduled").await;
        assert_eq!(result.is_ok(), n == 1);
    }
    assert_eq!(log.lock().unwrap().len(), 2);
    service.abort()
}
