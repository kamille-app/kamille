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
 "sections":[],"labels":[],"items":[{"id":"t","content":"item","project_id":"in","due":{"date":"2026-12-01T17:30:00Z","timezone":"America/New_York"}},
 {"id":"s","content":"summer","project_id":"in","due":{"date":"2026-07-01T22:30:00Z","timezone":"CET"}}],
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

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_by_a_sync_job() {
    let port = std::env::var("PROBE_PG_PORT").unwrap();
    let password = std::env::var("PROBE_PG_PASSWORD").unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_refresh"
    ))
    .await
    .unwrap();
    let calls = Arc::new(Mutex::new(0));
    let seen = calls.clone();
    // The first answer waits until the account has been used.
    let (used, answer) = tokio::sync::watch::channel(false);
    let app = Router::new().route(
        "/oauth/access_token",
        post(move || {
            let n = {
                let mut calls = seen.lock().unwrap();
                *calls += 1;
                *calls
            };
            let mut answer = answer.clone();
            async move {
                answer.wait_for(|used| *used).await.unwrap();
                if n == 1 {
                    let token =
                        json!({"access_token":"new","refresh_token":"next","expires_in":3600});
                    (StatusCode::OK, Json(token))
                } else {
                    (
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error":"invalid_grant"})),
                    )
                }
            }
        }),
    );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let service = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let grant = start(&db, "job", "scheduled").await.unwrap().unwrap();
    let mut run = Run::new(&db, "job", grant).unwrap();
    run.http.fixture(url);

    // Two refreshes send one request. The account stays unlocked meanwhile.
    let other = async {
        while *calls.lock().unwrap() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let step = run.once("views", json!({}));
        let step = tokio::time::timeout(Duration::from_secs(15), step);
        step.await.expect("the account is locked").unwrap();
        used.send(true).unwrap();
    };
    let (one, two, ()) = tokio::join!(run.access(None), run.access(None), other);
    let (token, iv) = one.unwrap();
    assert_eq!(token, "new");
    assert_eq!(two.unwrap(), (token.clone(), iv.clone()));
    assert_eq!(run.access(None).await.unwrap(), (token, iv.clone()));
    assert_eq!(*calls.lock().unwrap(), 1);

    // A refusal still ends the run and asks for a new connection.
    assert!(run.access(Some(&iv)).await.is_err());
    assert_eq!(*calls.lock().unwrap(), 2);
    assert!(start(&db, "job", "scheduled").await.unwrap().is_none());
    service.abort()
}
