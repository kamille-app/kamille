use super::{URL, check};
use reqwest::{Client, Method};
use serde_json::{Value, json};

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let fitness = |path: &str| format!("{URL}/api/v1/fitness/{path}");
    let get = |path: &str| client.get(fitness(path)).bearer_auth(token);
    let write = |method: Method, path: &str, n: u32| {
        client
            .request(method, fitness(path))
            .bearer_auth(token)
            .header(
                "Idempotency-Key",
                format!("854eaf6f-280a-4c95-a8ef-{n:012}"),
            )
    };
    check(
        client.get(fitness("routines")).header("cookie", cookie),
        401,
    )
    .await;
    check(
        client
            .get(format!(
                "{URL}/api/v1/training-week?date=2026-01-14&timeZone=UTC"
            ))
            .bearer_auth(token),
        200,
    )
    .await;
    check(
        client
            .get(format!("{URL}/api/v1/health/days/2026-02-30"))
            .bearer_auth(token),
        422,
    )
    .await;
    check(get("routines?limit=0"), 422).await;
    check(get("workouts/not-an-id"), 404).await;
    check(
        client
            .post(fitness("workouts/not-an-id/refresh"))
            .bearer_auth(token),
        404,
    )
    .await;
    for (service, key, status) in [
        ("hevy", "  ", 422),
        ("whoop", "fake", 403),
        ("spotify", "fake", 404),
    ] {
        check(
            client
                .put(fitness(&format!("connections/{service}")))
                .bearer_auth(token)
                .json(&json!({"apiKey":key})),
            status,
        )
        .await;
    }
    check(
        client
            .delete(fitness("connections/spotify"))
            .bearer_auth(token),
        404,
    )
    .await;
    check(get("workouts?timeZone=America/Toronto"), 200).await;
    check(get("workouts?timeZone=unknown"), 422).await;
    check(get("live-workout"), 200).await;
    check(
        client
            .post(fitness("exercises"))
            .bearer_auth(token)
            .json(&json!({})),
        422,
    )
    .await;
    let exercise = "74cbac90-cf12-4c98-acec-0bd975589932";
    let payload = json!({"id":exercise,"name":"  App curl ","trackingType":"weight_reps","primaryMuscles":["biceps","biceps"],
        "secondaryMuscles":["biceps","forearms"],"userId":"auth-linked"});
    let post = || write(Method::POST, "exercises", 1).json(&payload);
    let result = check(post(), 201).await.json::<Value>().await.unwrap();
    assert_eq!(result["name"], "App curl");
    assert_eq!(result["secondaryMuscles"], json!(["forearms"]));
    let replay = check(post(), 201).await;
    assert_eq!(replay.headers()["idempotency-replayed"], "true");
    let changed = json!({"name":"App extension","trackingType":"duration","equipment":null,"primaryMuscles":["biceps"],"secondaryMuscles":[],"instructions":null});
    let path = format!("exercises/{exercise}");
    let conflict = check(write(Method::PUT, &path, 1).json(&changed), 409)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(conflict["error"]["code"], "idempotency_key_reused");
    check(write(Method::PUT, &path, 2).json(&changed), 200).await;
    let routine = "b40fd913-8974-4d8b-bd6b-437eda167231";
    let draft = json!({"id":routine,"name":" App routine ","exercises":[{"exerciseId":exercise,"sets":[{"kind":"working","durationSeconds":5}]}]});
    let saved = check(write(Method::POST, "routines", 3).json(&draft), 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(saved["name"], "App routine");
    assert_eq!(saved["exercises"][0]["sets"][0]["kind"], "working");
    let deleted = || write(Method::DELETE, &format!("routines/{routine}"), 4);
    check(deleted(), 204).await;
    assert_eq!(
        check(deleted(), 204).await.headers()["idempotency-replayed"],
        "true"
    );
    check(write(Method::DELETE, &path, 5), 204).await;
    let id = "a162cc32-1b02-4c44-8b36-68d67b2c14f1";
    let progress = json!({"id":id,"date":"2026-01-14","measurements":[{"name":"Weight","kind":"weight","unit":"kg","value":70.125}]});
    let saved = check(
        write(Method::POST, "body-check-ins", 6).json(&progress),
        201,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(saved["measurements"][0]["value"], 70.13);
    let path = format!("body-check-ins/{id}");
    check(write(Method::DELETE, &path, 7), 204).await;
    check(get(&path), 404).await;

    let activity = "22de9f6f-9335-433c-9b8a-72dbb202532f";
    let mut log = json!({"id":activity,"title":"Lunch walk","sport":"walk","startedAt":"2025-07-01T12:00:00.000Z","durationSeconds":900,"visibility":"private","caloriesKcal":55,"exercises":[]});
    let saved = check(write(Method::POST, "workouts", 8).json(&log), 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(saved["caloriesKcal"], 55);
    let path = format!("workouts/{activity}");
    let item = check(get(&format!("{path}?timeZone=America/Toronto")), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(item, saved);
    check(get(&format!("{path}?timeZone=unknown")), 422).await;
    check(
        client
            .post(fitness(&format!("{path}/refresh")))
            .bearer_auth(token),
        422,
    )
    .await;
    log["notes"] = Value::Null;
    log["distanceMeters"] = json!(1000);
    log["averageHeartRateBpm"] = Value::Null;
    let changed = check(write(Method::PUT, &path, 9).json(&log), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(changed["distanceMeters"], 1000);
    check(write(Method::DELETE, &path, 10), 204).await;
    let live = "5707a888-428f-41b2-848c-8f5725592f42";
    let start = json!({"id":live,"startedAt":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true)});
    let current = check(write(Method::POST, "live-workout", 11).json(&start), 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(current["workout"]["id"], live);
    // Replay a versioned edit, then read the saved state through the SQL reader.
    let mut edit = current["workout"].clone();
    edit["title"] = json!("App training");
    let save = || write(Method::PUT, &format!("live-workout/{live}"), 13).json(&edit);
    let saved = check(save(), 200).await.json::<Value>().await.unwrap();
    assert_eq!(saved["workout"]["version"], 2);
    assert_eq!(
        check(save(), 200).await.headers()["idempotency-replayed"],
        "true"
    );
    let current = check(get("live-workout"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(current["workout"], saved["workout"]);
    check(
        write(Method::DELETE, &format!("live-workout/{live}"), 12),
        204,
    )
    .await;
    check(write(Method::POST, "live-workout", 11).json(&start), 404).await;
}
