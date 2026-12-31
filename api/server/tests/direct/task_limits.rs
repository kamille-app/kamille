use super::{LOGIN, ORIGIN, URL, check, database};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, header};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;

struct Account<'a> {
    client: &'a Client,
    cookie: String,
    token: String,
}

impl Account<'_> {
    fn web(&self, method: Method, path: &str, sent: Value) -> RequestBuilder {
        self.client
            .request(method, format!("{URL}/api/tasks{path}"))
            .header("cookie", &self.cookie)
            .header("origin", ORIGIN)
            .json(&sent)
    }
    fn app(&self, method: Method, path: &str, sent: Value) -> RequestBuilder {
        self.keyed(Uuid::new_v4(), method, &format!("/tasks{path}"), sent)
    }
    fn keyed(&self, key: Uuid, method: Method, path: &str, sent: Value) -> RequestBuilder {
        self.client
            .request(method, format!("{URL}/api/v1{path}"))
            .bearer_auth(&self.token)
            .header("idempotency-key", key.to_string())
            .json(&sent)
    }
}

async fn body(request: RequestBuilder, status: u16) -> Value {
    check(request, status).await.json().await.unwrap()
}

/// What one account may add and how its changes line up, with a fixture account
/// that is almost full beside the usual one.
pub async fn run(client: &Client, cookie: &str, token: &str) {
    let login = || {
        client
            .post(format!("{URL}{LOGIN}"))
            .json(&json!({"email":"auth-room@example.test","password":"Café parity 42"}))
    };
    let browser = check(login().header("origin", ORIGIN), 200).await;
    let session = browser
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.contains("HttpOnly; SameSite=Lax; Secure"))
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let app = check(login(), 200).await;
    let full = Account {
        client,
        cookie: session.into(),
        token: app.headers()["set-auth-token"].to_str().unwrap().into(),
    };
    let usual = Account {
        client,
        cookie: cookie.into(),
        token: token.into(),
    };
    allowance(&full).await;
    selections(&usual).await;
    tokio::join!(lanes(&usual, &full), accepted_sync(&full));
}

async fn allowance(full: &Account<'_>) {
    let id = |n| format!("70000000-0000-4000-8000-00000000000{n}");
    let path = |n| format!("/{}", id(n));
    let post = |path: &str, sent: Value| full.web(Method::POST, path, sent);
    let patch = |n, sent| full.web(Method::PATCH, &path(n), sent);
    let refused = async |request| {
        let reply = body(request, 403).await;
        assert!(reply["error"].as_str().unwrap().contains("100,000 tasks"));
    };
    let app_refused = async |request| {
        let reply = body(request, 409).await;
        assert_eq!(reply["error"]["code"], "not_allowed");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains("100,000 tasks"));
    };

    // Three more fit, so a task that is copied with its three subtasks does not.
    refused(post(&format!("{}/duplicate", path(1)), json!({}))).await;
    let copies = json!({"action":"duplicate","taskIds":[id(1), id(2)]});
    refused(post("/bulk", copies)).await;
    // The last three, each sent again below.
    let copy = json!({"action":"duplicate","taskIds":[id(4)],"clientRequestId":Uuid::new_v4()});
    let copied = || post("/bulk", copy.clone());
    assert_eq!(body(copied(), 200).await["done"], 1);
    let new = json!({"content":"The last one","clientRequestId":Uuid::new_v4()});
    let created = || post("", new.clone());
    let made = body(created(), 201).await;
    let key = Uuid::new_v4();
    let from_app = |title: &str| {
        let sent = json!({"id":key,"title":title});
        full.keyed(key, Method::POST, "/tasks", sent)
    };
    let kept = body(from_app("From the app"), 201).await;

    // Now nothing can be added, from the website or from the app.
    refused(post("", json!({"content":"One more"}))).await;
    refused(post(&format!("{}/duplicate", path(3)), json!({}))).await;
    let new = json!({"id":Uuid::new_v4(),"title":"One more"});
    app_refused(full.app(Method::POST, "", new)).await;
    let copy = json!({"id":Uuid::new_v4()});
    app_refused(full.app(Method::POST, &format!("{}/duplicate", path(3)), copy)).await;
    let copies = json!({"action":"duplicate","taskIds":[id(3)]});
    app_refused(full.app(Method::POST, "/bulk", copies)).await;

    // What was saved is not refused when it is sent again.
    assert_eq!(body(copied(), 200).await["done"], 1);
    let again = body(created(), 200).await;
    assert_eq!(again["task"]["id"], made["task"]["id"]);
    let again = check(from_app("From the app"), 201).await;
    assert_eq!(again.headers()["idempotency-replayed"], "true");
    assert_eq!(again.json::<Value>().await.unwrap()["id"], kept["id"]);
    let other = body(from_app("Something else"), 409).await;
    assert_eq!(other["error"]["code"], "idempotency_key_reused");

    // Everything else works. Deleting makes no room, because the task is kept.
    body(patch(3, json!({"content":"Renamed","priority":4})), 200).await;
    body(post(&format!("{}/close", path(4)), json!({})), 200).await;
    body(post(&format!("{}/reopen", path(4)), json!({})), 200).await;
    let done = json!({"action":"complete","taskIds":[id(4)]});
    assert_eq!(body(post("/bulk", done), 200).await["done"], 1);
    body(full.web(Method::DELETE, &path(5), json!({})), 200).await;
    refused(post("", json!({"content":"Instead"}))).await;

    // Descriptions can get longer while there is room for the text, and shorter
    // at any time.
    let long = "語".repeat(16_000);
    body(patch(1, json!({"description":long})), 200).await;
    body(patch(2, json!({"description":long})), 200).await;
    refused(patch(3, json!({"description":long}))).await;
    let version =
        body(patch(3, json!({"description":"Short"})), 200).await["task"]["version"].clone();
    let longer = json!({"version":version,"description":long});
    app_refused(full.app(Method::PATCH, &path(3), longer)).await;
    // The descriptions of projects and sections count too.
    let named = json!({"name":"Plain","description":"Short"});
    let project = body(post("/projects", named), 201).await["project"].clone();
    let at = format!("/projects/{}", project["id"].as_str().unwrap());
    refused(full.web(Method::PATCH, &at, json!({"description":long}))).await;
    let section = json!({"name":"Long","projectId":project["id"],"description":long});
    refused(post("/sections", section)).await;
    let new = json!({"id":Uuid::new_v4(),"name":"Long","description":long});
    app_refused(full.app(Method::POST, "/projects", new)).await;
    body(patch(1, json!({"description":"Shorter"})), 200).await;
    body(patch(3, json!({"description":long})), 200).await;
}

async fn selections(usual: &Account<'_>) {
    let bulk = |action: &str, count: usize| {
        let ids: Vec<_> = (0..count).map(|_| Uuid::new_v4()).collect();
        usual.web(
            Method::POST,
            "/bulk",
            json!({"action":action,"taskIds":ids}),
        )
    };
    let refused = body(bulk("duplicate", 101), 400).await;
    assert_eq!(
        refused["error"],
        "You can duplicate at most 100 tasks at once."
    );
    // More than the app takes at once is not counted.
    let ids: Vec<_> = (0..26).map(|_| Uuid::new_v4()).collect();
    let sent = json!({"action":"duplicate","taskIds":ids});
    body(usual.app(Method::POST, "/bulk", sent), 422).await;
    // These name no task of the account, so each is skipped.
    assert_eq!(body(bulk("delete", 500), 200).await["skipped"], 500);
    for _ in 0..10 {
        assert_eq!(body(bulk("duplicate", 100), 200).await["skipped"], 100);
    }
    let limited = check(bulk("duplicate", 1), 429).await;
    assert!(limited.headers().contains_key(header::RETRY_AFTER));
    // The app shares the count, and other changes go on.
    let sent = json!({"action":"duplicate","taskIds":[Uuid::new_v4()]});
    let limited = check(usual.app(Method::POST, "/bulk", sent), 429).await;
    assert!(limited.headers().contains_key(header::RETRY_AFTER));
    assert_eq!(body(bulk("delete", 1), 200).await["skipped"], 1);
}

/// A sync that was accepted goes on when its connection is locked for longer
/// than a look at its progress waits. No worker runs it here.
async fn accepted_sync(account: &Account<'_>) {
    let writer = sqlx::PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let hold = async {
        loop {
            let mut held = writer.begin().await.unwrap();
            // This locks the connection. Its answer tells of the other request.
            let state: Value =
                sqlx::query_scalar("SELECT kamille_api_mobile_sync('auth-room',$1,'hevy',NULL)")
                    .bind(Uuid::new_v4())
                    .fetch_one(&mut *held)
                    .await
                    .unwrap();
            let accepted = state["status"] == "cooldown";
            if accepted {
                tokio::time::sleep(Duration::from_millis(5500)).await;
            }
            held.rollback().await.unwrap();
            if accepted {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let ask = account
        .client
        .post(format!("{URL}/api/v1/connections/hevy/sync"))
        .bearer_auth(&account.token);
    let (reply, ()) = tokio::join!(body(ask, 200), hold);
    assert_eq!(reply["connection"]["isSyncing"], true);
    assert_eq!(reply["changes"], Value::Null);
    writer.close().await;
}

async fn lanes(usual: &Account<'_>, other: &Account<'_>) {
    let made = body(
        usual.web(Method::POST, "", json!({"content":"In line"})),
        201,
    )
    .await;
    let path = format!("/{}", made["task"]["id"].as_str().unwrap());
    let change = |priority: u8| usual.web(Method::PATCH, &path, json!({"priority":priority}));
    // Stands for a long change of an account: the lock that each of its changes
    // takes in the database.
    let writer = sqlx::PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let hold = async |user: &str| {
        let mut held = writer.begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1||':task-tree')::bigint)")
            .bind(user)
            .execute(&mut *held)
            .await
            .unwrap();
        held
    };
    let hold_key = async |user: &str, key: Uuid| {
        let mut held = writer.begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('api-v1-key:'||$1||':'||$2)::bigint)")
            .bind(user)
            .bind(key.to_string())
            .execute(&mut *held)
            .await
            .unwrap();
        held
    };
    let quick = async || {
        let started = Instant::now();
        let sent = json!({"priority":2});
        let path = "/70000000-0000-4000-8000-000000000001";
        body(other.web(Method::PATCH, path, sent), 200).await;
        assert!(started.elapsed() < Duration::from_secs(3));
    };

    // The clients of these changes go away before the answer. The first change
    // still runs, the others never start, and the other account goes on.
    let held = hold("auth-parity").await;
    for i in 0..8 {
        let left = change(1 + i % 4).timeout(Duration::from_millis(100));
        assert!(left.send().await.is_err());
    }
    quick().await;
    // Those that keep waiting are told when to come back. The first in line
    // gets its turn and gives up on the lock, the other gives up on its turn.
    let come_back = |reply: Response| {
        assert_eq!(reply.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(reply.headers()[header::RETRY_AFTER], "5");
    };
    let sent = json!({"version":1,"title":"In line"});
    let waiting = tokio::join!(
        change(3).send(),
        usual.app(Method::PATCH, &path, sent.clone()).send(),
        quick()
    );
    come_back(waiting.0.unwrap());
    come_back(waiting.1.unwrap());
    // Whoever was first, both ways into the database say so.
    let also = hold("auth-room").await;
    let batch = json!({"action":"delete","taskIds":[Uuid::new_v4()]});
    let waiting = tokio::join!(
        usual.app(Method::PATCH, &path, sent).send(),
        other.web(Method::POST, "/bulk", batch).send()
    );
    come_back(waiting.0.unwrap());
    come_back(waiting.1.unwrap());
    // Two waits in one statement, first for the key, are cut off by its time
    // limit instead of the limit for a lock.
    let key = Uuid::new_v4();
    let first = hold_key("auth-room", key).await;
    let path_of_other = "/tasks/70000000-0000-4000-8000-000000000001";
    let sent = json!({"version":1,"title":"In line"});
    let waiting = tokio::join!(
        other.keyed(key, Method::PATCH, path_of_other, sent).send(),
        async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            first.rollback().await.unwrap();
        }
    );
    come_back(waiting.0.unwrap());
    also.rollback().await.unwrap();
    held.rollback().await.unwrap();

    // The same while only the task is held, which comments wait for as well.
    let mut held = writer.begin().await.unwrap();
    sqlx::query("SELECT kamille_api_task_thread('auth-parity',$1,$2,NULL,'read','{}',NULL,NULL)")
        .bind(Uuid::new_v4())
        .bind(Uuid::parse_str(&path[1..]).unwrap())
        .execute(&mut *held)
        .await
        .unwrap();
    let thread = format!("{path}/comments");
    let comment = || json!({"content":"In line"});
    for _ in 0..4 {
        for request in [
            usual.web(Method::POST, &thread, comment()),
            usual.app(Method::POST, &thread, comment()),
        ] {
            let left = request.timeout(Duration::from_millis(100));
            assert!(left.send().await.is_err());
        }
    }
    quick().await;
    held.rollback().await.unwrap();

    // And while a key is held, for requests that repeat it.
    let key = Uuid::new_v4();
    let held = hold_key("auth-parity", key).await;
    let repeat = || {
        let sent = json!({"inApp":{"friendRequests":false}});
        usual.keyed(key, Method::PATCH, "/settings/notifications", sent)
    };
    let mut waiting = tokio::task::JoinSet::new();
    for _ in 0..8 {
        waiting.spawn(repeat().send());
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    quick().await;
    held.rollback().await.unwrap();
    while let Some(reply) = waiting.join_next().await {
        let reply = reply.unwrap().unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
    }

    // Changes at the same time are all saved, one after the other.
    let before = body(usual.web(Method::GET, &path, Value::Null), 200).await["task"]["version"]
        .as_i64()
        .unwrap();
    let label = |n: u8| {
        let sent =
            json!({"action":"labels","taskIds":[&path[1..]],"addLabels":[format!("line-{n}")]});
        body(usual.web(Method::POST, "/bulk", sent), 200)
    };
    tokio::join!(label(1), label(2), label(3), label(4), label(5), label(6));
    let after = body(usual.web(Method::GET, &path, Value::Null), 200).await;
    assert_eq!(after["task"]["version"].as_i64().unwrap(), before + 6);
    assert_eq!(after["task"]["labels"].as_array().unwrap().len(), 6);
    body(usual.web(Method::DELETE, &path, json!({})), 200).await;
    writer.close().await;
}
