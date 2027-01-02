//! Food in the app on a server that can not save, and on one without background jobs. What
//! needs neither works on both.
use super::{
    client, database,
    direct_reads::trap,
    direct_sharing::{Person, Way, body},
    start_behind, start_with,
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
async fn food_without_saving_or_jobs() {
    let (proxy, asked) = trap().await;
    let client = client();
    let auth_url = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let auth = PgPool::connect(&auth_url).await.unwrap();
    let server = start_behind(&client, &auth_url, false, Some(&proxy)).await;
    let cook = Person::sign_in(&client, &auth, "food-cook", 0).await;
    let guest = Person::sign_in(&client, &auth, "food-guest", 0).await;

    drop(server);
    let server = start_behind(&client, &auth_url, true, Some(&proxy)).await;
    read_only(&cook, &guest).await;
    drop(server);
    sqlx::query("SELECT social_test.workers_elsewhere()")
        .execute(&auth)
        .await
        .unwrap();
    auth.close().await;
    let off = [
        "KAMILLE_STANDALONE",
        "KAMILLE_RUST_JOBS",
        "KAMILLE_RUST_PICTURES",
    ];
    let off = off.map(|name| (name, "0"));
    let _server = start_with(&client, &auth_url, false, Some(&proxy), &off).await;
    without_jobs(&cook, &guest).await;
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

async fn without_jobs(cook: &Person<'_>, guest: &Person<'_>) {
    let due = get(guest, "plan", 200).await;
    assert_eq!(due["checkIn"]["status"], "pending");
    let friends = get(cook, "recipes?scope=friends", 200).await;
    assert_eq!(names(&friends), ["Oats of a friend"]);
    assert_eq!(get(cook, "photo-uploads", 200).await["items"], json!([]));

    let entry = send(cook, Method::POST, "entries", eaten(2), 201).await;
    assert_eq!(entry["nutrients"]["caloriesKcal"].as_f64(), Some(100.));
    let path = format!("entries/{}", entry["id"].as_str().unwrap());
    let entry = send(cook, Method::PATCH, &path, json!({"quantity":1}), 200).await;
    assert_eq!(entry["nutrients"]["caloriesKcal"].as_f64(), Some(50.));
    let goal = json!({"goal":{"type":"maintain","ratePercentPerWeek":0,"targetWeightKg":null}});
    let plan = send(cook, Method::PATCH, "plan", goal, 200).await;
    assert_eq!(plan["goal"]["type"], "maintain");
    let recipe = json!({"id":"fe120000-0000-4000-8000-000000000003","name":"New oats","description":null,
        "servings":2,"prepMinutes":null,"cookMinutes":null,"cookedWeightGrams":null,"sourceUrl":null,
        "ingredients":[],"steps":["Mix."]});
    let recipe = send(cook, Method::POST, "recipes", recipe, 201).await;
    assert_eq!(recipe["name"], "New oats");
}
