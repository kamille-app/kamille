//! Direct bearer-client nutrition scenarios, with no web server running.
use super::{URL, check};
use reqwest::{Client, Method};
use serde_json::{Value, json};
use uuid::Uuid;

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let get = |path: &str| {
        client
            .get(format!("{URL}/api/v1/nutrition/{path}"))
            .bearer_auth(token)
    };
    let write = |method: Method, path: &str, key: Uuid| {
        client
            .request(method, format!("{URL}/api/v1/nutrition/{path}"))
            .bearer_auth(token)
            .header("Idempotency-Key", key.to_string())
    };
    check(
        client
            .get(format!("{URL}/api/v1/nutrition/days/2025-09-10"))
            .header("cookie", cookie),
        401,
    )
    .await;
    check(get("days/2026-02-29"), 422).await;
    check(get("foods?q=x"), 422).await;
    check(get("foods/barcode/not-a-barcode"), 422).await;
    check(get("check-ins?limit=0"), 422).await;
    check(get("custom-foods?limit=1"), 200).await;
    check(get("recipes/764395c3-09cc-49dd-9f20-93d987122fac"), 404).await;
    let key = Uuid::new_v4();
    let id = Uuid::new_v4();
    let drink = json!({"id":id,"date":"2025-09-10","time":"09:07","volumeMl":215.35,"userId":"auth-provider"});
    let log = || write(Method::POST, "water", key).json(&drink);
    let (a, b) = tokio::join!(check(log(), 201), check(log(), 201));
    assert_ne!(
        a.headers().contains_key("idempotency-replayed"),
        b.headers().contains_key("idempotency-replayed")
    );
    let expected = json!({"id":id,"date":"2025-09-10","time":"09:07","volumeMl":215.4});
    assert_eq!(a.json::<Value>().await.unwrap(), expected);
    assert_eq!(b.json::<Value>().await.unwrap(), expected);
    let conflict = check(
        write(Method::POST, "water?changed=1", key).json(&drink),
        409,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(conflict["error"]["code"], "idempotency_key_reused");
    let remove_key = Uuid::new_v4();
    let remove = || write(Method::DELETE, &format!("water/{id}"), remove_key);
    check(remove(), 204).await;
    assert_eq!(
        check(remove(), 204).await.headers()["idempotency-replayed"],
        "true"
    );
    check(log(), 404).await;
    let restored = check(
        write(Method::POST, &format!("water/{id}/restore"), Uuid::new_v4()),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(restored, expected);
    let entry_id = Uuid::new_v4();
    let entry = json!({"id":entry_id,"date":"2025-09-10","kind":"quick_add","time":"19:40","name":"Soup","nutrients":{"caloriesKcal":113.5,"proteinGrams":3}});
    let result = check(
        write(Method::POST, "entries", Uuid::new_v4()).json(&entry),
        201,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(result["id"], entry_id.to_string());
    assert_eq!(result["nutrients"]["proteinGrams"].as_f64(), Some(3.));
    let day = check(
        write(Method::PATCH, "days/2025-09-10", Uuid::new_v4()).json(&json!({"notes":" tea "})),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(day["notes"], "tea");
    assert_eq!(day["entries"][0]["name"], "Soup");
    assert_eq!(day["fluid"]["water"][0], expected);
    check(
        write(
            Method::DELETE,
            &format!("entries/{entry_id}"),
            Uuid::new_v4(),
        ),
        204,
    )
    .await;
}
