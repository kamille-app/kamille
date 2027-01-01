use super::{LOGIN, ORIGIN, URL, check};
use reqwest::{Client, Method};
use serde_json::{Value, json};
use std::time::Instant;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpSocket, TcpStream},
};
use uuid::Uuid;

/// The limits of a filter's query and of what its view holds, on a fixture
/// account of its own.
pub async fn run(client: &Client) {
    let login = || {
        client
            .post(format!("{URL}{LOGIN}"))
            .json(&json!({"email":"auth-filters@example.test","password":"Café parity 42"}))
    };
    let browser = check(login().header("origin", ORIGIN), 200).await;
    let cookie = browser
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
    let token = app.headers()["set-auth-token"].to_str().unwrap();
    let web = async |method: Method, path: &str, sent: Value, status: u16| -> Value {
        let mut request = client
            .request(method.clone(), format!("{URL}/api/tasks{path}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN);
        if method != Method::GET {
            request = request.json(&sent);
        }
        check(request, status).await.json().await.unwrap()
    };
    let phone = async |method: Method, path: &str, sent: Value, status: u16| -> Value {
        let mut request = client
            .request(method.clone(), format!("{URL}/api/v1/tasks/filters{path}"))
            .bearer_auth(token);
        if method != Method::GET {
            request = request
                .header("idempotency-key", Uuid::new_v4().to_string())
                .json(&sent);
        }
        check(request, status).await.json().await.unwrap()
    };
    let lists = |n: usize| vec!["p1"; n].join(",");
    let refused = "A query can have at most 32 lists.";

    // Saved from the website and from the app, new and changed.
    let sent = |query: &str| json!({"name":"Limits","query":query});
    let saved = web(Method::POST, "/filters", sent(&lists(32)), 201).await;
    let id = saved["filter"]["id"].as_str().unwrap();
    let path = format!("/filters/{id}");
    let no = web(Method::POST, "/filters", sent(&lists(33)), 400).await;
    assert!(no.to_string().contains(refused), "{no}");
    let no = web(Method::PATCH, &path, sent(&lists(33)), 400).await;
    assert!(no.to_string().contains(refused), "{no}");
    let own = Uuid::new_v4();
    let sent = |n| json!({"id":own,"name":"Phone limits","query":lists(n)});
    let no = phone(Method::POST, "", sent(33), 422).await;
    assert_eq!(no["error"]["issues"][0]["path"], "query");
    phone(Method::POST, "", sent(32), 201).await;
    let no = phone(
        Method::PATCH,
        &format!("/{own}"),
        json!({"version":1,"query":lists(33)}),
        422,
    )
    .await;
    assert_eq!(no["error"]["issues"][0]["message"], refused);

    // The view says why it is empty, on both routes.
    let view = async |id: &str| -> (Value, Value) {
        let path = format!("/filters/{id}/tasks?today=2026-12-31");
        let web = web(Method::GET, &path, Value::Null, 200).await;
        let app = phone(
            Method::GET,
            &format!("/{id}?timeZone=UTC"),
            Value::Null,
            200,
        )
        .await;
        assert_eq!(web["error"], app["queryError"]);
        assert_eq!(web.get("accountLimit"), app.get("accountLimit"));
        assert_eq!(app["timeZone"], "UTC");
        assert_eq!(
            web["groups"].as_array().unwrap().len(),
            app["groups"].as_array().unwrap().len()
        );
        (web, app)
    };
    let empty = async |id: &str, reason: &str| {
        let (web, _) = view(id).await;
        assert!(web["error"].as_str().unwrap().contains(reason), "{reason}");
        assert_eq!(web["groups"], json!([]));
        assert_eq!(web["filter"]["id"], id);
        web.get("accountLimit").cloned()
    };
    // No other query would help here, unlike below.
    let limit = Some(json!(true));
    assert_eq!(empty(id, "5,000 open tasks").await, limit);
    // An assistant hears the same reason, but not what is wrong with a query.
    let mint = client
        .post(format!("{URL}/api/muse/token"))
        .header("cookie", cookie)
        .header("origin", ORIGIN)
        .json(&json!({"label":"Filters"}));
    let mint = check(mint, 201).await.json::<Value>().await.unwrap();
    let assistant = async |id: &str| -> String {
        let call = json!({"name":"list_tasks","arguments":{"view":"filter","filterId":id}});
        client
            .post(format!("{URL}/mcp"))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(mint["token"].as_str().unwrap())
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":call}))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
    };
    let told = assistant(id).await;
    assert!(told.contains("5,000 open tasks"), "{told}");

    // With one task less, every group has the same three tasks in order.
    web(
        Method::DELETE,
        "/60000000-0000-4000-8000-000000005001",
        json!({}),
        200,
    )
    .await;
    let (page, app) = view(id).await;
    assert_eq!(page["error"], Value::Null);
    assert_eq!(page["groups"].as_array().unwrap().len(), 32);
    for (group, sent) in std::iter::zip(
        page["groups"].as_array().unwrap(),
        app["groups"].as_array().unwrap(),
    ) {
        assert_eq!(group["title"], "p1");
        assert_eq!(group, &page["groups"][0]);
        assert_eq!(sent, &app["groups"][0]);
        for (i, name) in ["Task 1", "Task 2", "Task 3"].iter().enumerate() {
            assert_eq!(group["tasks"][i]["content"], *name);
            assert_eq!(sent["tasks"][i]["title"], *name);
        }
        assert_eq!(group["tasks"].as_array().unwrap().len(), 3);
    }

    // A filter that was stored without this check, as an import does.
    let writer = sqlx::PgPool::connect(&super::database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let stored: Value = sqlx::query_scalar(
        "SELECT public.kamille_api_task_structure('auth-filters',gen_random_uuid(),'filter',NULL,$1)",
    )
    .bind(json!({"name":"Imported","query":lists(33)}))
    .fetch_one(&writer)
    .await
    .unwrap();
    writer.close().await;
    let imported = stored["filter"]["id"].as_str().unwrap();
    assert_eq!(empty(imported, refused).await, None);
    let told = assistant(imported).await;
    assert!(told.contains("This saved filter cannot be run."), "{told}");
    let path = format!("/filters/{imported}");
    // It can be renamed as it is, and works again with a shorter query.
    web(Method::PATCH, &path, json!({"name":"Renamed"}), 200).await;
    empty(imported, refused).await;
    web(Method::PATCH, &path, json!({"query":"all"}), 200).await;
    let (page, _) = view(imported).await;
    assert_eq!(page["groups"][0]["tasks"].as_array().unwrap().len(), 5000);
    let query = json!({"query":"all, all, all, all"});
    web(Method::PATCH, &path, query, 200).await;
    assert_eq!(empty(imported, "too many tasks").await, None);

    // Clients that only read the start of a large view do not stop the next
    // one, up to three. After that the account waits, until one of them goes.
    web(Method::PATCH, &path, json!({"query":"all, all"}), 200).await;
    let mut slow = Vec::new();
    for _ in 0..3 {
        slow.push(unread(imported, cookie).await);
    }
    let started = Instant::now();
    let later = tokio::join!(
        client
            .get(format!("{URL}/api/tasks{path}/tasks?today=2026-12-31"))
            .header("cookie", cookie)
            .send(),
        client
            .get(format!("{URL}/api/v1/tasks/filters/{id}?timeZone=UTC"))
            .bearer_auth(token)
            .send(),
    );
    assert!(started.elapsed().as_secs() >= 4);
    for (response, app) in [(later.0.unwrap(), false), (later.1.unwrap(), true)] {
        assert_eq!(response.status(), 429);
        assert_eq!(response.headers()["retry-after"], "5");
        let error = response.json::<Value>().await.unwrap()["error"].take();
        if app {
            assert_eq!(error["code"], "rate_limited");
        } else {
            assert!(error.as_str().unwrap().contains("still loading"));
        }
    }
    slow.pop();
    view(id).await;
    drop(slow);

    // The same for long descriptions, once their project counts.
    let project = |n| format!("/projects/10000000-0000-4000-8000-00000000006{n}");
    web(Method::PATCH, &project(2), json!({"isArchived":true}), 200).await;
    let (page, _) = view(imported).await;
    assert_eq!(page["groups"][1]["tasks"], json!([]));
    // Counted as it is sent, where a control character takes six bytes.
    web(Method::PATCH, &project(4), json!({"isArchived":false}), 200).await;
    let query = json!({"query":"all"});
    web(Method::PATCH, &path, query, 200).await;
    assert_eq!(empty(imported, "too many tasks").await, None);
    web(Method::PATCH, &project(3), json!({"isArchived":false}), 200).await;
    assert_eq!(empty(id, "8 MB of descriptions").await, limit);
}

/// Asks for a view and reads no further than its status.
async fn unread(id: &str, cookie: &str) -> TcpStream {
    let url = URL.to_string();
    let address = url.strip_prefix("http://").unwrap();
    let socket = TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(16 * 1024).unwrap();
    let mut stream = socket.connect(address.parse().unwrap()).await.unwrap();
    let path = format!("/api/tasks/filters/{id}/tasks?today=2026-12-31");
    let request = format!("GET {path} HTTP/1.1\r\nhost: {address}\r\ncookie: {cookie}\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut status = [0; 12];
    stream.read_exact(&mut status).await.unwrap();
    assert_eq!(&status, b"HTTP/1.1 200");
    stream
}
