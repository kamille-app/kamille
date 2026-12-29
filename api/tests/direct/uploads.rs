use super::{ORIGIN, URL, check, database};
use reqwest::Client;
use serde_json::{Value, json};
use uuid::Uuid;

pub async fn run(client: &Client, cookie: &str) -> Uuid {
    let post = |name: &str| {
        client
            .post(format!("{URL}/api/uploads/{name}"))
            .header("origin", ORIGIN)
            .header("cookie", cookie)
    };
    let mut request =
        json!({"category":"profile","filename":"a.png","sizeBytes":113,"contentType":"image/png"});
    check(post("presign").json(&json!({"category":"general","filename":"a.svg","sizeBytes":1,"contentType":"image/svg+xml"})),400).await;
    request["userId"] = json!("somebody-else");
    let draft = check(post("presign").json(&request), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let signed = draft["putUrl"].as_str().unwrap();
    assert!(signed.starts_with("https://storage.example.test/images/users/auth-parity/profile/"));
    assert!(signed.contains("X-Amz-Expires=600"));
    assert!(!signed.contains("synthetic-only"));
    let id = draft["fileId"].as_str().unwrap().parse::<Uuid>().unwrap();
    check(
        post("complete").json(&json!({"fileId":Uuid::new_v4()})),
        404,
    )
    .await;
    // Exercise the storage transitions without issuing a live PUT. Verify the
    // replacement and the writeable address can never resolve to the same key.
    let pool = sqlx::PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let apply = |action: &'static str, d: Value| {
        let pool = &pool;
        async move {
            sqlx::query_scalar::<_, Option<Value>>(
                "SELECT public.kamille_api_direct_upload('auth-parity',$1,$2,$3,$4)",
            )
            .bind(Uuid::new_v4())
            .bind(id)
            .bind(action)
            .bind(d)
            .fetch_one(pool)
            .await
            .unwrap()
        }
    };
    let claim: Value =
        sqlx::query_scalar("SELECT public.kamille_api_upload('auth-parity',$1,$2,'claim',$3)")
            .bind(Uuid::new_v4())
            .bind(id)
            .bind(json!({"etag":"lease","contentType":"image/png","sizeBytes":113}))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(claim["claimed"], true);
    let key = &draft["key"];
    let stage = apply(
        "stage",
        json!({"lease":"lease","key":key,"extension":"webp","size":80}),
    )
    .await
    .unwrap();
    assert_ne!(stage["key"], *key);
    let mut publish = json!({"lease":"wrong","key":key,"stage":stage["id"]});
    assert!(apply("finish", publish.clone()).await.is_none());
    publish["lease"] = json!("lease");
    let file = apply("finish", publish.clone()).await.unwrap();
    assert_eq!(file["is_public"], false);
    assert_eq!(file["key"], stage["key"]);
    assert_eq!(file["status"], "verified");
    assert!(apply("finish", publish).await.is_none());
    let mut variant = json!({"key":file["key"],"variant":"small","size":30});
    let row = apply("variant", variant.clone()).await.unwrap();
    variant["id"] = row["id"].clone();
    assert_eq!(apply("promote", variant).await.unwrap()["variant"], "small");
    pool.close().await;
    id
}
