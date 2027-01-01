use super::*;
use axum::{Json, Router, extract::Request, http::StatusCode};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
#[tokio::test]
#[ignore = "isolated worker database and loopback provider only"]
async fn spotify_round_trip() {
    let port = std::env::var("PROBE_PG_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let password = std::env::var("PROBE_PG_PASSWORD")
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_spotify"
    ))
    .await
    .unwrap();
    let grants = Arc::new(AtomicUsize::new(0));
    let count = grants.clone();
    let stamp = (Utc::now() - chrono::Duration::minutes(1)).to_rfc3339();
    let app=Router::new().fallback(move|req:Request|{
 let grant=count.clone();let stamp=stamp.clone();
 async move{
 let track=json!({"id":"a","type":"track","name":"Synthetic","album":{"id":"b","name":"Fixture"},"artists":[{"id":"c","name":"Test"}]});
 if req.uri().path()=="/token"{
 grant.fetch_add(1,Ordering::SeqCst);
 return Ok(Json(json!({"access_token":"short","expires_in":3600})))
 }
 assert_eq!(req.headers()["authorization"],"Bearer short");
 let out=match req.uri().path(){
 "/me"=>json!({"id":"listener"}),
 "/me/player/recently-played"=>json!({"items":[{"track":track,"played_at":stamp,"context":{"uri":"spotify:playlist:p"}}]}),
 "/me/top/artists"=>json!({"items":track["artists"]}),
 "/me/top/tracks"=>json!({"items":[track]}),
 "/me/playlists"=>json!({"items":[{"id":"p","name":"Party","public":true,"owner":{"id":"listener"},"snapshot_id":"first"},{"id":"z","name":"Not mine","public":true,"owner":{"id":"them"},"snapshot_id":"old"}]}),
 "/playlists/z/items"=>return Err(StatusCode::FORBIDDEN),
 "/playlists/p/items"=>json!({"items":[{"track":track,"added_by":{"id":"listener"},"added_at":stamp},{"track":null}]}),
 "/me/tracks"=>json!({"items":[{"track":track,"added_at":stamp}],"total":1}),
 _=>panic!("unexpected fixture path")
 };
 Ok(Json(out))
 }});
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let api = Provider {
        client: Client::builder().no_proxy().build().unwrap(),
        token_url: format!("{base}/token"),
        base,
        id: "test".into(),
        secret: "test".into(),
        key: Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap(),
    };
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for _ in 0..2 {
        assert_eq!(
            run(&db, &api).await.unwrap(),
            json!({"checked":1,"failed":0})
        )
    }
    assert_eq!(grants.load(Ordering::SeqCst), 1);
    server.abort();
}
