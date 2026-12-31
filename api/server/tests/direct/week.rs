use super::{ORIGIN, URL, check};
use reqwest::Client;
use serde_json::{Value, json};

pub async fn run(client: &Client, cookie: &str) {
    let web = |path: &str| {
        client
            .get(format!("{URL}/api/{path}"))
            .header("cookie", cookie)
    };
    let change = |method| {
        client
            .request(method, format!("{URL}/api/settings/weather"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    check(web("weather/places?q=x"), 200).await;
    check(web("weather?start=2026-06-01&end=2026-12-01"), 400).await;
    check(
        change(reqwest::Method::PUT)
            .json(&json!({"temperatureUnit":"c","place":{"name":"A","latitude":91,"longitude":0}})),
        400,
    )
    .await;
    let value=check(change(reqwest::Method::PUT).json(&json!({"temperatureUnit":"f","place":{"name":"  Test  ","latitude":12.32,"longitude":-41.8}})),200).await.json::<Value>().await.unwrap();
    assert_eq!(value["location"]["name"], "Test");
    assert_eq!(value["temperatureUnit"], "f");
    let db = sqlx::PgPool::connect(&super::database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    sqlx::query_scalar::<_,Value>("SELECT public.kamille_api_direct_weather('auth-parity',$1,'store',$2)")
        .bind(uuid::Uuid::new_v4()).bind(json!({"start":"2025-01-01","end":"2025-01-01","lat":123,"lon":-418,"offset":0,"at":"2025-01-02T00:00:00","days":[{"day":"2025-01-01","high":22,"low":11,"code":2,"mm":1}]}))
        .fetch_one(&db).await.unwrap();
    db.close().await;
    let result = check(web("weather?start=2025-01-01&end=2025-01-01"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(result["days"][0]["kind"], "observed");
    assert_eq!(result["days"][0]["temperatureMaxC"], 22);
    assert!(result["location"].get("latitude").is_none());
    let empty = check(change(reqwest::Method::DELETE), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(empty["location"], Value::Null);
    assert_eq!(empty["temperatureUnit"], "f");
    for path in [
        "health/whoop",
        "dashboard/media",
        "fitness/summary",
        "weekly-goals",
    ] {
        check(web(path), 200).await;
    }
    let range = "from=2026-11-01&to=2026-11-08";
    for chart in [
        "fitness/overview",
        "fitness/tops",
        "fitness/timeseries",
        "areas",
    ] {
        check(web(&format!("analytics/{chart}")), 400).await;
        check(
            web(&format!("analytics/{chart}?{range}&area=tasks&tz=UTC")),
            200,
        )
        .await;
    }
    let path = "training-week?timeZone=UTC";
    let week = check(web(path), 200).await.json::<Value>().await.unwrap();
    let today = week["days"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["isToday"] == true)
        .unwrap();
    assert_eq!(today["privateCounter"]["count"], 0);
    let post = |action: &str| {
        client
            .post(format!("{URL}/api/training-week"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
            .json(&json!({"action":action,"requestId":"a3333333-aaaa-4000-8000-000000000000"}))
    };
    check(post("log"), 204).await;
    check(post("log"), 204).await;
    let week = check(web(path), 200).await.json::<Value>().await.unwrap();
    let today = week["days"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["isToday"] == true)
        .unwrap();
    assert_eq!(today["privateCounter"]["count"], 1);
    assert_eq!(
        today["privateCounter"]["lastTime"].as_str().unwrap().len(),
        5
    );
    check(post("undo"), 204).await;
    check(post("undo"), 409).await;
    let goals = |payload: Value| {
        client
            .patch(format!("{URL}/api/weekly-goals?timeZone=UTC"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
            .json(&payload)
    };
    check(goals(json!({"goal":"food","target":8})), 400).await;
    for (goal, n) in [("tasks", 73), ("workouts", 4), ("food", 6)] {
        let reply = check(goals(json!({"goal":goal,"target":n})), 200)
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(reply["goals"][goal]["target"], n);
    }
}
