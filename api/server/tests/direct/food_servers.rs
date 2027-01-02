//! Food in the app on a server that cannot save. What does not need to works there.
use super::{
    client, database,
    direct_reads::trap,
    direct_sharing::{Person, Way, body},
    start_behind,
};
use reqwest::Method;
use serde_json::{Value, json};
use sqlx::PgPool;

fn id(n: u8) -> String {
    format!("fb110000-0000-4000-8000-0000000000{n:02}")
}
async fn get(person: &Person<'_>, path: &str, status: u16) -> Value {
    let request = person.get(Way::App, &format!("nutrition/{path}"));
    body(request, status).await
}
async fn send(person: &Person<'_>, method: Method, path: &str, sent: Value, status: u16) -> Value {
    println!("{method} {path} {sent}");
    let path = format!("nutrition/{path}");
    body(person.send(Way::App, method, &path, sent), status).await
}
fn eaten(n: u8) -> Value {
    json!({"id":format!("fe120000-0000-4000-8000-0000000000{n:02}"),"kind":"food","date":"2021-04-06",
        "time":"07:45","foodId":id(11),"servingLabel":"Cup","quantity":2})
}
fn names(list: &Value) -> Vec<&str> {
    let items = list["items"].as_array().unwrap().iter();
    items.map(|item| item["name"].as_str().unwrap()).collect()
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn food_without_saving() {
    let (proxy, asked) = trap().await;
    let client = client();
    let auth_url = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let auth = PgPool::connect(&auth_url).await.unwrap();
    let server = start_behind(&client, &auth_url, false, Some(&proxy)).await;
    let cook = Person::sign_in(&client, &auth, "food-cook", 0).await;
    let guest = Person::sign_in(&client, &auth, "food-guest", 0).await;

    drop(server);
    let _server = start_behind(&client, &auth_url, true, Some(&proxy)).await;
    read_only(&cook, &guest).await;
    assert_eq!(asked.lock().unwrap().join(" "), "");
}

async fn read_only(cook: &Person<'_>, guest: &Person<'_>) {
    // A check-in that is due has to be saved before it shows.
    let plan = get(cook, "plan", 200).await;
    assert_eq!(plan["program"]["targets"]["caloriesKcal"], 2000);
    assert!(plan["nextCheckInOn"].is_string());
    let refused = get(guest, "plan", 503).await;
    assert_eq!(refused["error"]["code"], "unavailable");
    get(cook, "plan?timeZone=Example/Nowhere", 422).await;

    // No address can be signed, so the pictures have none. All else is there.
    let own = get(cook, "recipes", 200).await;
    assert_eq!(names(&own), ["Oats with a photo", "Plain oats"]);
    let photo = json!({"id":id(1),"url":null,"thumbnailUrl":null,"width":800,"height":600});
    assert_eq!(own["items"][0]["photo"], photo);
    assert!(own["items"][1]["photo"].is_null());
    assert!(own["items"][0]["owner"]["avatarUrl"].is_null());
    let one = get(cook, &format!("recipes/{}", id(22)), 200).await;
    assert_eq!(one["photo"], photo);
    let friends = get(guest, "recipes?scope=friends", 200).await;
    assert_eq!(names(&friends), ["Oats with a photo", "Plain oats"]);
    let one = get(guest, &format!("recipes/{}", id(21)), 200).await;
    assert_eq!(one["isMine"], false);

    let food = get(cook, "foods/barcode/40600063", 200).await;
    assert_eq!(food["id"], id(11));
    for path in ["photo-uploads", "expenditure", "days/2021-04-06"] {
        get(cook, path, 200).await;
    }
    let refused = [
        (Method::POST, "entries", eaten(1)),
        (Method::PATCH, "plan", json!({"currentWeightKg":70})),
        (Method::DELETE, &format!("recipes/{}", id(21)), Value::Null),
    ];
    for (method, path, sent) in refused {
        let answer = send(cook, method, path, sent, 503).await;
        assert_eq!(answer["error"]["code"], "unavailable");
    }
}
