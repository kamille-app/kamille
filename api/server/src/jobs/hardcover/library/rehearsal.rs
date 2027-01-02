use super::*;
use axum::{Json, Router, routing::post};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
#[ignore = "isolated worker database and loopback provider only"]
async fn shelf_round_trip() {
    let port = std::env::var("PROBE_PG_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let password = std::env::var("PROBE_PG_PASSWORD").unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_shelf"
    ))
    .await
    .unwrap();
    let created = Arc::new(AtomicUsize::new(0));
    let writes = created.clone();
    let app=Router::new().route("/",post(move|Json(body):Json<Value>|{
 let writes=writes.clone();
 async move{
 let doc=body["query"].as_str().unwrap();
 assert_eq!(doc.matches('{').count(),doc.matches('}').count());
 let vars=&body["variables"];
 let data=match doc.split([' ', '(']).nth(1).unwrap(){
 "KamilleSearch"=>json!({"search":{"results":{"hits":[{"document":{"id":"987","title":"Fixture search","author_names":["Writer"],"pages":234}}]}}}),
 "KamilleBooksByIds"=>json!({"books":[{"id":987,"title":"Fixture details","pages":235,"default_physical_edition":{"isbn_13":"9780000000987"}}]}),
 "KamilleLibrary"=>json!({"user_books":[{"id":7,"book_id":100,"status_id":2,"privacy_setting_id":3,"date_added":"2026-01-01","updated_at":"2026-01-01T00:00:00Z","book":{"id":100,"title":"Fixture"},"user_book_reads":[{"id":10,"started_at":"2026-01-01","progress":24}]}]}),
 "KamilleBooksOnShelf"=>{assert_eq!(vars["bookIds"],json!([99]));json!({"user_books":[]})}
 "KamilleInsertUserBook"=>{
 assert_eq!(vars["object"]["book_id"],99);assert_eq!(vars["object"]["privacy_setting_id"],3);
 writes.fetch_add(1,Ordering::SeqCst);
 json!({"insert_user_book":{"id":8,"user_book":{"id":8,"user_id":29,"book_id":99,"status_id":3,"privacy_setting_id":3,"date_added":"2026-01-02","updated_at":"2026-01-02T00:00:00Z","user_book_reads":[]}}})
 }
 "GetLibraryChanges"=>json!({"user_books":[]}),
 "GetLibraryIds"=>json!({"user_books":[{"id":7},{"id":8}]}),
 _=>panic!("unexpected query"),
 };
 Json(json!({"data":data}))
 }
 }));
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", socket.local_addr().unwrap());
    let service = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    for i in 0..2 {
        let grant = call(&db, "shelf", "start", json!({"trigger":"scheduled"}))
            .await
            .unwrap()
            .unwrap();
        let mut run = Run::new(&db, "shelf", grant).unwrap();
        run.client.fixture(url.clone());
        let result = run.execute(false).await;
        assert!(
            result.is_ok(),
            "round {i}, requests {}, failures {}",
            run.requests,
            run.failed
        );
        assert_eq!(run.full, i == 0);
        assert_eq!(run.sent[0], 1 - i);
    }
    assert_eq!(created.load(Ordering::SeqCst), 1);
    super::super::interactive::rehearse(&db, &url).await;
    service.abort()
}

/// One sync of the person, without the queue.
pub(in crate::jobs::hardcover) async fn once(db: &PgPool, user: &str) -> Value {
    let grant = call(db, user, "start", json!({"trigger":"scheduled"})).await;
    let Ok(Some(grant)) = grant else {
        return json!("not started");
    };
    let result = Run::new(db, user, grant).unwrap().execute(false).await;
    result.unwrap_or_else(|()| json!("failed"))
}
