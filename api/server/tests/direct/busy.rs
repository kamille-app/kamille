use super::{
    URL, check, database,
    direct_connector_handshake::grant,
    direct_sharing::{Person, Way, body},
};
use reqwest::{Method, RequestBuilder, Response, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

const DAY: &str = "2026-03-04";

/// Says that the same request can be sent again, in the words of its route.
async fn come_back(reply: Response) {
    let path = reply.url().path().to_owned();
    assert_eq!(reply.status(), 503, "{path}");
    assert_eq!(reply.headers()[header::RETRY_AFTER], "5", "{path}");
    let reply: Value = reply.json().await.unwrap();
    let error = &reply["error"];
    let message = error.as_str().or(error["message"].as_str()).unwrap();
    assert!(message.contains("Nothing was wrong"), "{path}: {message}");
}

/// Changes of nutrition and workouts while the database is busy. Five of them
/// wait for a lock that is held until every answer is there, and take all
/// connections for changes, so that the next ones do not even get one.
pub async fn run(person: &Person<'_>) {
    let bearer = grant(person, "read write").await;
    let keyed = |key: Uuid, path: &str, sent: Value| {
        let mut name = header::HeaderMap::new();
        name.insert("idempotency-key", key.to_string().parse().unwrap());
        person
            .send(Way::App, Method::POST, path, sent)
            .headers(name)
    };
    let water = |key: Uuid| {
        let sent = json!({"id":key,"date":DAY,"time":"06:00","volumeMl":250});
        keyed(key, "nutrition/water", sent)
    };
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let start = |key: Uuid| {
        keyed(
            key,
            "fitness/live-workout",
            json!({"id":key,"startedAt":now}),
        )
    };
    let web = |path: &str, sent: Value| person.send(Way::Web, Method::POST, path, sent);
    let entry = || {
        let sent = json!({"localDate":DAY,"loggedHour":7,"kind":"quick_add","name":"Busy","caloriesKcal":100});
        web("nutrition/entries", sent)
    };
    let editor = || web("fitness/live", json!({}));
    let assistant = || {
        let sent = json!({"localDate":DAY,"loggedHour":8,"volumeMl":250,"clientRequestId":"busy"});
        person
            .client
            .post(format!("{URL}/mcp"))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(&bearer)
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
                "params":{"name":"log_water","arguments":sent}}))
    };

    let writer = PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let keys: [Uuid; 4] = std::array::from_fn(|_| Uuid::new_v4());
    let mut held = writer.begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtext('api-v1-key:'||$1||':'||k)::bigint) FROM unnest($2) k",
    )
    .bind(person.id)
    .bind(keys.map(|k| k.to_string()))
    .execute(&mut *held)
    .await
    .unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtext($1||':nutrition:busy')::bigint),
          pg_advisory_xact_lock(hashtext('nutrition-log:'||$1),($2::date-DATE '1900-01-01')*24+7),
          kamille_api_live_editor($1,$3,'start',NULL,NULL)",
    )
    .bind(person.id)
    .bind(DAY)
    .bind(Uuid::new_v4())
    .execute(&mut *held)
    .await
    .unwrap();

    let send = |request: RequestBuilder| tokio::spawn(async { request.send().await.unwrap() });
    // Until so many of the server's connections wait, or the first gave up.
    let waiting = async |count: i64, first: &tokio::task::JoinHandle<Response>| {
        while !first.is_finished()
            && count
                > sqlx::query_scalar::<_, i64>(
                    "SELECT count(*) FROM pg_stat_activity
                     WHERE application_name='kamille-api-writer' AND wait_event_type='Lock'",
                )
                .fetch_one(&writer)
                .await
                .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let tool = send(assistant());
    waiting(1, &tool).await;
    let locked = [water(keys[0]), start(keys[1]), entry(), editor()].map(send);
    waiting(5, &tool).await;
    let full = [water(keys[2]), start(keys[3]), entry(), editor()].map(send);
    // The tools are not reached: who is asking cannot be looked up either.
    let asked = send(assistant());

    for reply in locked.into_iter().chain(full) {
        come_back(reply.await.unwrap()).await;
    }
    let reply = asked.await.unwrap();
    if reply.status() == 503 {
        come_back(reply).await;
    }
    let reply: Value = tool.await.unwrap().json().await.unwrap();
    assert_eq!(reply["result"]["isError"], true);
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Nothing was wrong"), "{text}");

    // The same requests work afterwards, and none of them was saved before.
    held.rollback().await.unwrap();
    writer.close().await;
    check(water(keys[0]), 201).await;
    check(entry(), 201).await;
    let reply: Value = assistant().send().await.unwrap().json().await.unwrap();
    assert!(reply["result"]["isError"] != true, "{reply}");
    let day = body(person.get(Way::App, &format!("nutrition/days/{DAY}")), 200).await;
    assert_eq!(day["fluid"]["water"].as_array().unwrap().len(), 2);
    assert_eq!(day["entries"].as_array().unwrap().len(), 1);
    let live = body(editor(), 201).await;
    let live = format!("fitness/live/{}", live["workout"]["id"].as_str().unwrap());
    check(
        person.send(Way::Web, Method::DELETE, &live, Value::Null),
        204,
    )
    .await;
    check(start(keys[1]), 201).await;
    let live = format!("fitness/live-workout/{}", keys[1]);
    check(
        person.send(Way::App, Method::DELETE, &live, Value::Null),
        204,
    )
    .await;
}
