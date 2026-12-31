// Real bearer HTTP, restricted reader/writer and no gateway.
use super::{URL, check};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};
use uuid::Uuid;

async fn body(request: RequestBuilder, status: u16) -> Value {
    let response = check(request, status).await;
    assert!(!response.headers().contains_key("x-kamille-write"));
    response.json().await.unwrap()
}

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let url = |path: &str| format!("{URL}/api/v1/tasks{path}");
    let app = |method: Method, path: &str| client.request(method, url(path)).bearer_auth(token);
    let get = |path: &str| app(Method::GET, path);
    let write = |method: Method, path: &str, key: Uuid| {
        app(method, path).header("idempotency-key", key.to_string())
    };
    check(client.get(url("/overview")).header("cookie", cookie), 401).await;
    check(get("/30000000-0000-4000-8000-000000000002"), 404).await;
    check(get("/sync?limit=501"), 422).await;
    let first = body(get("/sync?limit=1&cursor=malformed"), 200).await;
    assert_eq!(first["reset"], true);
    assert_eq!(first["hasMore"], true);
    let mut page = first;
    for _ in 0..32 {
        let raw = page["cursor"].as_str().unwrap();
        let path = format!("/sync?limit=500&cursor={raw}");
        let next = body(get(&path), 200).await;
        assert_eq!(next["reset"], false);
        assert_eq!(body(get(&path), 200).await, next);
        page = next;
        if page["hasMore"] == false {
            break;
        }
    }
    assert_eq!(page["hasMore"], false);
    let sync_path = format!("/sync?cursor={}", page["cursor"].as_str().unwrap());
    assert_eq!(body(get(&sync_path), 200).await["cursor"], page["cursor"]);
    let cursor = body(get("/changes"), 200).await["cursor"]
        .as_str()
        .unwrap()
        .to_string();
    let poll = || get(&format!("/changes?cursor={cursor}"));
    assert_eq!(body(poll(), 200).await["changed"], false);
    let productivity = body(get("/productivity?refresh=true"), 200).await;
    assert_eq!(productivity["availability"], "todoist_not_connected");
    assert_eq!(productivity["isStale"], false);
    check(get("/productivity?refresh=1"), 422).await;
    for route in ["/today", "/upcoming", "/overview", "/statistics"] {
        check(get(&format!("{route}?timeZone=Not/AZone")), 422).await;
        for (zone, wire) in [("US/Eastern", "US/Eastern"), ("%2B0530", "+0530")] {
            let result = body(get(&format!("{route}?timeZone={zone}")), 200).await;
            assert_eq!(result["timeZone"], wire);
        }
    }
    check(get("/quick-add?text=Run&ignore=bad"), 422).await;
    let quick = body(
        get("/quick-add").query(&[
            ("text", "🏃 Run tomorrow at 9am p2 @home"),
            ("ignore", "priority:p2"),
        ]),
        200,
    )
    .await;
    assert_eq!(quick["title"], "🏃 Run p2");
    assert_eq!(quick["matches"][0]["start"], 7);
    assert_eq!(quick["due"]["time"], "09:00");
    assert_eq!(quick["labels"], json!(["Home"]));
    let view = body(get("/overview?timeZone=UTC"), 200).await;
    let project = view["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "10000000-0000-4000-8000-000000000001")
        .unwrap();
    let id = Uuid::new_v4();
    let sent =
        json!({"id":id,"projectId":project["id"],"title":" Test a mobile task ","priority":1});
    check(app(Method::POST, "").json(&sent), 422).await;
    let key = Uuid::new_v4();
    let add = || write(Method::POST, "", key).json(&sent);
    let created = body(add(), 201).await;
    assert_eq!(created["id"], json!(id));
    assert_eq!(created["title"], "Test a mobile task");
    assert_eq!(created["priority"], 1);
    let delta = body(get(&sync_path), 200).await;
    assert_eq!(delta["reset"], false);
    assert!(
        delta["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == json!(id))
    );
    assert!(created.get("content").is_none());
    assert_eq!(body(poll(), 200).await["changed"], true);
    assert_eq!(
        body(
            write(Method::POST, "", key)
                .json(&json!({"id":id,"projectId":project["id"],"title":"different"})),
            409
        )
        .await["error"]["code"],
        "idempotency_key_reused"
    );
    let path = format!("/{id}");
    let comments = format!("{path}/comments");
    assert_eq!(
        body(get(&comments), 200).await["availability"],
        "todoist_not_connected"
    );
    assert_eq!(
        body(
            write(Method::POST, &comments, Uuid::new_v4())
                .json(&json!({"content":"Hello","accountId":"forged"})),
            409
        )
        .await["error"]["code"],
        "todoist_not_connected"
    );
    let edited = body(
        write(Method::PATCH, &path, Uuid::new_v4()).json(&json!({"version":1,"title":"Revised"})),
        200,
    )
    .await;
    assert_eq!(edited["version"], 2);
    let replay = check(add(), 201).await;
    assert_eq!(replay.headers()["idempotency-replayed"], "true");
    assert_eq!(replay.json::<Value>().await.unwrap(), edited);
    assert_eq!(body(get(&path), 200).await["task"], edited);
    let scheduled = body(
        write(Method::POST, &format!("/{id}/reschedule"), Uuid::new_v4())
            .json(&json!({"version":2,"date":"2026-12-29"})),
        200,
    )
    .await;
    assert_eq!(scheduled["due"]["date"], "2026-12-29");
    let filter_id = Uuid::new_v4();
    let filter_key = Uuid::new_v4();
    let make = |query: &str| {
        write(Method::POST, "/filters", filter_key)
            .json(&json!({"id":filter_id,"name":"Saved","query":query}))
    };
    let bad = body(make("due: impossible"), 422).await;
    assert_eq!(bad["error"]["issues"][0]["path"], "query");
    let query = r"search: Revised & (due: December 29th\, 2026 | assigned to: me), search: Revised & !added by: me";
    assert_eq!(body(make(query), 201).await["id"], json!(filter_id));
    let filter_path = format!("/filters/{filter_id}");
    let result = body(get(&format!("{filter_path}?timeZone=UTC")), 200).await;
    assert!(result["queryError"].is_null());
    assert_eq!(result["groups"][0]["tasks"][0]["id"], json!(id));
    assert_eq!(result["groups"][1]["tasks"], json!([]));
    check(get(&format!("{filter_path}?timeZone=Bad/Zone")), 422).await;
    check(write(Method::DELETE, &filter_path, Uuid::new_v4()), 204).await;
    // A plain completion uses the same receipt path as a recurring task.
    let plain = body(
        write(Method::POST, &format!("/{id}/reschedule"), Uuid::new_v4())
            .json(&json!({"version":scheduled["version"],"date":null})),
        200,
    )
    .await;
    assert_eq!(plain["due"], Value::Null);
    let closed = body(
        write(Method::POST, &format!("/{id}/complete"), Uuid::new_v4())
            .json(&json!({"version":plain["version"]})),
        200,
    )
    .await;
    assert_eq!(closed["task"]["isCompleted"], true);
    assert_eq!(closed["completion"]["taskId"], json!(id));
    let deletion = Uuid::new_v4();
    check(write(Method::DELETE, &path, deletion), 204).await;
    assert_eq!(
        check(write(Method::DELETE, &path, deletion), 204)
            .await
            .headers()["idempotency-replayed"],
        "true"
    );
    check(get(&path), 404).await;
    let delta = body(get(&sync_path), 200).await;
    assert!(
        delta["deleted"]["taskIds"]
            .as_array()
            .unwrap()
            .contains(&json!(id))
    );
    let view = json!({"view":"today","viewId":null,"groupBy":"project","sortBy":"priority","sortOrder":"asc","showCompleted":true,"priority":1,"label":null});
    assert_eq!(
        body(
            write(Method::PUT, "/view-options", Uuid::new_v4()).json(&view),
            200
        )
        .await,
        view
    );
    let label = Uuid::new_v4();
    let made = body(
        write(Method::POST, "/labels", Uuid::new_v4())
            .json(&json!({"id":label,"name":"mobile-label","order":7})),
        201,
    )
    .await;
    assert_eq!(made["id"], json!(label));
    assert_eq!(made["order"], 7);
    let path = format!("/labels/{label}");
    let conflict = body(
        write(Method::PATCH, &path, Uuid::new_v4()).json(&json!({"version":42,"name":"stale"})),
        409,
    )
    .await;
    assert_eq!(conflict["error"]["code"], "version_conflict");
    assert_eq!(conflict["error"]["current"], made);
    let label_view = json!({"view":"label","viewId":label,"groupBy":null,"sortBy":"priority","sortOrder":"asc","showCompleted":false,"priority":null,"label":null});
    let view_id = Uuid::new_v4();
    let save_view = || write(Method::PUT, "/view-options", view_id).json(&label_view);
    assert_eq!(body(save_view(), 200).await, label_view);
    assert_eq!(
        check(save_view(), 200).await.headers()["idempotency-replayed"],
        "true"
    );
    let project_id = Uuid::new_v4();
    let section_id = Uuid::new_v4();
    let project_path = format!("/projects/{project_id}");
    let section_path = format!("/sections/{section_id}");
    let saved = body(
        write(Method::POST, "/projects", Uuid::new_v4())
            .json(&json!({"name":"Task list","id":project_id,"order":18})),
        201,
    )
    .await;
    assert_eq!(saved["id"], json!(project_id));
    assert_eq!(saved["order"], 18);
    let saved = body(
        write(Method::POST, "/sections", Uuid::new_v4())
            .json(&json!({"name":"Next","id":section_id,"projectId":project_id,"order":5})),
        201,
    )
    .await;
    assert_eq!(saved["id"], json!(section_id));
    assert_eq!(saved["order"], 5);
    let patch = body(
        write(Method::PATCH, &section_path, Uuid::new_v4()).json(&json!({"version":1,"order":7})),
        200,
    )
    .await;
    assert_eq!(patch["order"], 7);
    check(write(Method::DELETE, &section_path, Uuid::new_v4()), 204).await;
    check(write(Method::DELETE, &project_path, Uuid::new_v4()), 204).await;
    let disconnected = body(
        write(Method::PATCH, "/productivity/goals", Uuid::new_v4()).json(&json!({"daily":3})),
        409,
    )
    .await;
    assert_eq!(disconnected["error"]["code"], "todoist_not_connected");
    check(write(Method::DELETE, &path, Uuid::new_v4()), 204).await;

    let task = Uuid::new_v4();
    let path = format!("/{task}");
    let key = Uuid::new_v4();
    let add_repeat = || {
        write(Method::POST, "?timeZone=UTC", key)
            .json(&json!({"id":task,"quickAdd":"Exercise every day at 8am p2 @home"}))
    };
    let exercise = body(add_repeat(), 201).await;
    assert_eq!(exercise["title"], "Exercise");
    assert_eq!(exercise["due"]["time"], "08:00");
    assert_eq!(exercise["priority"], 2);
    let stale = body(
        write(Method::PATCH, &path, Uuid::new_v4()).json(&json!({"version":99,"title":"Stale"})),
        409,
    )
    .await;
    assert_eq!(stale["error"]["current"], exercise);
    let at = (chrono::Utc::now() - chrono::TimeDelta::hours(3))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let close_key = Uuid::new_v4();
    let complete = || {
        write(
            Method::POST,
            &format!("{path}/complete?timeZone=UTC"),
            close_key,
        )
        .json(&json!({"version":1,"completedAt":at}))
    };
    let result = body(complete(), 200).await;
    assert_eq!(result["task"]["isCompleted"], false);
    assert_ne!(result["task"]["due"]["date"], exercise["due"]["date"]);
    assert_eq!(result["completion"]["completedAt"], at);
    let again = check(complete(), 200).await;
    assert_eq!(again.headers()["idempotency-replayed"], "true");
    assert_eq!(again.json::<Value>().await.unwrap(), result);
    assert_eq!(body(add_repeat(), 201).await, result["task"]);
    let undo = format!(
        "/completions/{}/undo",
        result["completion"]["id"].as_str().unwrap()
    );
    let original = body(write(Method::POST, &undo, Uuid::new_v4()), 200).await;
    assert_eq!(original["due"], exercise["due"]);
    let copy = Uuid::new_v4();
    let duplicate = body(
        write(Method::POST, &format!("{path}/duplicate"), Uuid::new_v4()).json(&json!({"id":copy})),
        201,
    )
    .await;
    assert_eq!(duplicate["id"], json!(copy));
    let many = body(
        write(Method::POST, "/bulk", Uuid::new_v4())
            .json(&json!({"taskIds":[task,copy],"action":"labels","addLabels":["Weekly"]})),
        200,
    )
    .await;
    assert_eq!(many["changed"], 2);
    check(
        write(Method::POST, "/reorder-day", Uuid::new_v4()).json(&json!({"taskIds":[copy,task]})),
        200,
    )
    .await;
    for id in [task, copy] {
        check(
            write(Method::DELETE, &format!("/{id}"), Uuid::new_v4()),
            204,
        )
        .await;
    }
}
