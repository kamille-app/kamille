//! Invoked by scripts/queue-maintenance.sh inside a disposable database.
//! No production URL, keys, or provider requests.
use super::*;
use axum::{
    Json, Router,
    extract::Query,
    http::HeaderMap,
    routing::{get, post},
};
use kamille_platform::outside;
use std::{collections::HashMap, env};

/// The queued disconnections in order: Google accepts the first, refuses the
/// second, and a sync of the third is still running.
#[tokio::test]
#[ignore = "local PostgreSQL and restricted fixture logins only"]
async fn calendar_disconnect_tells_google() {
    let worker = env::var("JOBS_WORKER_URL").unwrap();
    let pool = PgPool::connect(&worker).await.unwrap();
    // The reader of the API, and one connection, to see what stays prepared on it.
    let reader = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&worker.replace("//km_test_worker:", "//km_calendar_reader:"))
        .await
        .unwrap();
    let tokens = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let seen = tokens.clone();
    let app = Router::new().route(
        "/oauth2.googleapis.com/revoke",
        post(|form: axum::Form<HashMap<String, String>>| async move {
            let mut seen = seen.lock().unwrap();
            seen.push(form["token"].clone());
            if seen.len() == 1 {
                axum::http::StatusCode::OK
            } else {
                axum::http::StatusCode::SERVICE_UNAVAILABLE
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    outside::stand_in_at(listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for calls in [1, 2, 2] {
        let google = Some(Google::fixture());
        let done = connection::drain_with(&pool, &reader, google).await;
        assert_eq!(done, Ok(true));
        assert_eq!(tokens.lock().unwrap().len(), calls);
    }
    assert_eq!(*tokens.lock().unwrap(), ["synthetic-only"; 2]);
    assert_eq!(
        connection::drain_with(&pool, &reader, None).await,
        Ok(false)
    );
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_prepared_statements")
        .persistent(false)
        .fetch_one(&reader)
        .await
        .unwrap();
    assert_eq!(kept > 0, *kamille_platform::database::PREPARE);
    server.abort();
}

#[tokio::test]
#[ignore = "local PostgreSQL and a restricted fixture login only"]
async fn calendar_round_trip() {
    let port = env::var("PROBE_PG_PORT").unwrap().parse::<u16>().unwrap();
    let password = env::var("PROBE_PG_PASSWORD")
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let pool = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_calendar"
    ))
    .await
    .unwrap();
    let app=Router::new()
   .route("/oauth2.googleapis.com/token",post(|form:axum::Form<HashMap<String,String>>|async move{
     if form["grant_type"]=="authorization_code" {
        assert_eq!(form["code_verifier"],"x".repeat(43));
        assert_eq!(form["redirect_uri"],format!("{}/api/integrations/google-calendar/callback", crate::origin::public()));
        let mut value=json!({"access_token":"renewed","expires_in":3600,
          "scope":"https://www.googleapis.com/auth/calendar.calendarlist.readonly https://www.googleapis.com/auth/calendar.events.readonly"});
        if form["code"]!="no-refresh"{value["refresh_token"]=json!("initial");}
        if form["code"]=="no-scope"{value["scope"]=json!("");}
        return Json(value);
     }
     assert_eq!(form["refresh_token"],"synthetic-only");
     Json(json!({"access_token":"renewed","expires_in":3600,"refresh_token":"rotated"}))
   }))
   .route("/www.googleapis.com/calendar/v3/users/me/calendarList",get(|headers:HeaderMap|async move{
     if headers["authorization"]=="Bearer synthetic-only"{
       return (axum::http::StatusCode::UNAUTHORIZED,Json(json!({})));
     }
     assert_eq!(headers["authorization"],"Bearer renewed");
     (axum::http::StatusCode::OK,Json(json!({"items":[{"primary":true,"id":"main","accessRole":"owner","summary":"Primary"}]})))
   }))
   .route("/www.googleapis.com/calendar/v3/calendars/main/events",get(|Query(q):Query<HashMap<String,String>>|async move{
      assert_eq!(q["maxAttendees"],"1");
      if let Some(page)=q.get("pageToken"){
         assert_eq!(page,"second");
         return Json(json!({"items":[{"id":"second","start":{"date":"2026-01-02"},"summary":"Private","description":"not collected"}]}))
      }
      Json(json!({"items":[{"id":"first","start":{"date":"2026-01-01"}},{"id":"omitted","status":"cancelled"}],"nextPageToken":"second"}))
   }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    outside::stand_in_at(listener.local_addr().unwrap());
    let google = Google::fixture();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let key = Key::load().unwrap();
    for _ in 0..2 {
        let counts = run_poll(&pool, &google, &key).await.unwrap();
        assert_eq!(
            counts,
            json!({"checked":1,"synced":1,"failed":0,"deferred":0,"busy":0})
        );
    }
    for (code, error) in [
        ("ok", None),
        ("no-scope", Some("google-calendar-scopes")),
        ("no-refresh", Some("google-calendar-refresh")),
    ] {
        let id = Uuid::new_v4();
        let packet = json!({"id":id,"user":"cal","provider":"google-calendar","operation":"link",
            "data":{"code":code,"verifier":"x".repeat(43)}});
        let (cipher, nonce) = key.seal(&packet.to_string()).unwrap();
        let claim = json!({"id":id,"user":"cal","operation":"link","cipher":cipher,"nonce":nonce});
        let outcome = connection::exchange(&key, &google, &claim).await;
        assert_eq!(outcome.as_ref().err().copied(), error);
        if let Ok(saved) = outcome {
            assert_eq!(saved["sources"][0]["name"], "Primary");
            assert_ne!(saved["access"], "renewed");
            assert_ne!(saved["refresh"], "initial");
        }
    }
    server.abort();
    pool.close().await;
}
