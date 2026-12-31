use super::{ORIGIN, URL, check, database};
use reqwest::Client;
use serde_json::{Value, json};
use uuid::Uuid;

pub async fn run(client: &Client, cookie: &str, token: &str, id: Uuid) {
    let post = |route: &str| {
        client
            .post(format!("{URL}/api/{route}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    let profile = "profile/set-picture";
    let visibility = "files/toggle-visibility";
    let foreign = "40000000-0000-4000-8000-000000000002";
    let pending = "40000000-0000-4000-8000-000000000004";
    check(
        post(profile).json(&json!({"fileId":id,"visibility":"world"})),
        400,
    )
    .await;
    check(
        post(visibility).json(&json!({"fileId":id,"isPublic":"true"})),
        400,
    )
    .await;
    check(post(profile).json(&json!({"fileId":foreign})), 404).await;
    check(
        post(visibility).json(&json!({"fileId":foreign,"isPublic":false})),
        404,
    )
    .await;
    check(
        post(profile).json(&json!({"fileId":pending,"keepCurrent":true})),
        400,
    )
    .await;
    check(
        post(visibility).json(&json!({"fileId":pending,"isPublic":true})),
        400,
    )
    .await;
    let result = check(
        post(profile).json(&json!({"fileId":id,"userId":"auth-provider","snapshot":"invalid"})),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(result["profilePicture"]["userId"], "auth-parity");
    assert_eq!(result["profilePicture"]["visibility"], "private");
    assert_eq!(result["file"]["id"], json!(id));
    let me = check(
        client
            .get(format!("{URL}/api/v1/me"))
            .bearer_auth(token)
            .header("x-kamille-user", "auth-provider"),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(me["id"], "auth-parity");
    assert_eq!(me["picture"], json!({"isPublic":false}));
    for key in ["avatarUrl", "largeAvatarUrl"] {
        let url = reqwest::Url::parse(me[key].as_str().unwrap()).unwrap();
        assert!(url.query_pairs().any(|(k, _)| k == "X-Amz-Signature"));
    }
    assert!(me.get("email").is_none());
    assert!(result.get("snapshot").is_none() && result.get("hidden").is_none());
    let result = check(
        post(visibility).json(&json!({"fileId":id,"isPublic":false})),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(result["file"]["isPublic"], false);
    // Exercise the same storage transitions against the restricted writer
    // without contacting S3. A stale checked version cannot be republished.
    let pool = sqlx::PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let apply = |action: &'static str, d: Value| {
        let pool = &pool;
        async move {
            sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_picture_change('auth-parity',$1,$2,$3,$4)",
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
    let start = apply("lookup", json!({})).await;
    let shown = apply(
        "visibility",
        json!({"snapshot":start["snapshot"],"show":true,"keep":false}),
    )
    .await;
    assert_eq!(shown["file"]["is_public"], true);
    let public = apply("lookup", json!({})).await;
    let keep = apply(
        "profile",
        json!({"snapshot":public["snapshot"],"show":false,"keep":true}),
    )
    .await;
    assert_eq!(keep["profile"]["visibility"], "public");
    let unchanged = apply("lookup", json!({})).await;
    let hidden = apply(
        "profile",
        json!({"snapshot":unchanged["snapshot"],"show":false,"keep":false}),
    )
    .await;
    assert_eq!(hidden["hidden"], json!([id]));
    let private = apply("lookup", json!({})).await;
    assert_eq!(private["move"], true);
    let stage = apply(
        "stage",
        json!({"snapshot":private["snapshot"],"extension":"webp","size":80}),
    )
    .await;
    assert_ne!(stage["key"], start["key"]);
    let rotated = apply(
        "rotate",
        json!({"snapshot":private["snapshot"],"stage":stage["id"]}),
    )
    .await;
    assert_ne!(rotated["snapshot"], private["snapshot"]);
    let reject = apply(
        "visibility",
        json!({"snapshot":private["snapshot"],"show":true,"keep":false}),
    )
    .await;
    assert_eq!(reject["code"], "stale");
    let done = apply("lookup", json!({})).await;
    assert_eq!(done["key"], stage["key"]);
    assert_eq!(done["public"], false);
    assert_eq!(done["move"], false);
    pool.close().await;

    let url = format!("{URL}/api/v1/me/picture");
    let keyed = |r: reqwest::RequestBuilder, n: u32| {
        r.bearer_auth(token).header(
            "Idempotency-Key",
            format!("80617eab-e96a-44df-a973-{n:012}"),
        )
    };
    let reserve = || {
        keyed(client.post(format!("{url}-uploads")), 1)
            .json(&json!({"contentType":"image/png","sizeBytes":99}))
    };
    let request = check(reserve(), 201).await.json::<Value>().await.unwrap();
    assert!(
        request["putUrl"]
            .as_str()
            .unwrap()
            .contains("X-Amz-Expires=600")
    );
    assert!(request.get("key").is_none());
    let replay = check(reserve(), 201).await;
    assert_eq!(replay.headers()["idempotency-replayed"], "true");
    assert_eq!(replay.json::<Value>().await.unwrap(), request);
    let assign =
        |id: &str| keyed(client.put(&url), 2).json(&json!({"uploadId":id,"isPublic":false}));
    check(assign(foreign), 404).await;
    check(assign(&id.to_string()), 200).await;
    let hide = || keyed(client.patch(&url), 3).json(&json!({"isPublic":false}));
    assert_eq!(
        check(hide(), 200).await.json::<Value>().await.unwrap()["picture"]["isPublic"],
        false
    );
    let delete = || keyed(client.delete(&url), 4);
    check(delete(), 204).await;
    assert_eq!(
        check(delete(), 204).await.headers()["idempotency-replayed"],
        "true"
    );
    check(
        keyed(client.patch(&url), 5).json(&json!({"isPublic":false})),
        404,
    )
    .await;
}
