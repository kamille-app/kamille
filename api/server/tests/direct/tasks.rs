use super::{ORIGIN, URL, check};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};

async fn body(req: RequestBuilder, status: u16) -> Value {
    let response = check(req, status).await;
    assert!(!response.headers().contains_key("x-kamille-write"));
    response.json().await.unwrap()
}

pub async fn run(client: &Client, cookie: &str, token: &str) -> String {
    let url = |path: &str| format!("{URL}/api/tasks{path}");
    let web = |method: Method, path: &str| {
        client
            .request(method, url(path))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    let get = |p: &str| web(Method::GET, p);
    let post = |p: &str| web(Method::POST, p);
    let patch = |p: &str| web(Method::PATCH, p);
    let delete = |p: &str| web(Method::DELETE, p);

    assert_eq!(body(get("/changes"), 200).await, json!({"revision":8}));
    assert_eq!(body(get("/karma"), 200).await, json!({"connected":false}));
    check(get("/history?events=task:added&since=2020-01-01"), 200).await;
    check(get("/history?events=no"), 400).await;
    check(get("/completions?limit=1000"), 400).await;
    check(get("/completions?since=2020-01-01T01:00:00%2B01:00"), 200).await;
    check(
        client
            .post(url("/labels"))
            .bearer_auth(token)
            .header("origin", ORIGIN)
            .json(&json!({"name":"not-allowed"})),
        401,
    )
    .await;
    check(
        client
            .post(url("/labels"))
            .header("cookie", cookie)
            .header("origin", "https://other.example")
            .json(&json!({"name":"not-allowed"})),
        403,
    )
    .await;
    check(
        post("/labels").json(&json!({"data":{"name":"private"}})),
        400,
    )
    .await;
    check(post("/labels").json(&json!({"name":"two words"})), 400).await;
    let made = body(
        post("/labels").json(
            &json!({"name":"  test-local  ","itemOrder":2.0,"userId":"auth-provider","id":"bad"}),
        ),
        201,
    )
    .await;
    let label = &made["label"];
    assert_eq!(label["name"], "test-local");
    assert_eq!(label["itemOrder"], 2);
    let path = format!("/labels/{}", label["id"].as_str().unwrap());
    assert_eq!(
        body(
            patch(&path).json(&json!({"color":"green","expectedVersion":1})),
            200
        )
        .await["label"]["color"],
        "green"
    );
    assert_eq!(
        body(
            patch(&path).json(&json!({"color":"red","expectedVersion":1})),
            409
        )
        .await["code"],
        "version_conflict"
    );
    assert_eq!(body(delete(&path), 200).await, json!({"deleted":true}));
    let filter = body(
        post("/filters").json(&json!({"name":"Direct","query":"today"})),
        201,
    )
    .await;
    let path = format!("/filters/{}", filter["filter"]["id"].as_str().unwrap());
    check(get(&format!("{path}/tasks?today=2026-03-01")), 200).await;
    check(get(&format!("{path}/tasks?today=2026-02-30")), 400).await;
    check(patch(&path).json(&json!({"isFavorite":true})), 200).await;
    check(delete(&path), 200).await;
    let view=body(web(Method::PUT,"/view-options").json(&json!({"viewKey":"today","groupedBy":null,"sortedBy":null,"sortOrder":"desc","priority":null,"showCompleted":false,"label":null})),200).await;
    assert!(view["viewOptions"]["sortOrder"].is_null());
    assert_eq!(view["viewOptions"]["version"], 1);
    let project = body(post("/projects").json(&json!({"name":"My project"})), 201).await;
    let project_id = project["project"]["id"].as_str().unwrap();
    let project_path = format!("/projects/{project_id}");
    check(
        patch(&project_path).json(&json!({"name":"My edited project","expectedVersion":1})),
        200,
    )
    .await;
    let section = body(
        post("/sections").json(&json!({"name":"Drafts","projectId":project_id})),
        201,
    )
    .await;
    let section_path = format!("/sections/{}", section["section"]["id"].as_str().unwrap());
    check(
        patch(&section_path).json(&json!({"description":"A place to start"})),
        200,
    )
    .await;
    let sub = body(
        post("/projects")
            .json(&json!({"name":"Nested","parentProjectId":project_id,"childOrder":25})),
        201,
    )
    .await;
    let sub_id = sub["project"]["id"].as_str().unwrap();
    let sub_path = format!("/projects/{sub_id}");
    assert_eq!(sub["project"]["childOrder"], 25);
    check(
        patch(&project_path).json(&json!({"parentProjectId":sub_id})),
        400,
    )
    .await;
    let moved = body(
        patch(&section_path).json(&json!({"projectId":sub_id,"sectionOrder":7})),
        200,
    )
    .await;
    assert_eq!(moved["section"]["projectId"], sub_id);
    let in_section = body(
        post("").json(
            &json!({"content":"Archive me","projectId":sub_id,"sectionId":moved["section"]["id"]}),
        ),
        201,
    )
    .await;
    let in_section_path = format!("/{}", in_section["task"]["id"].as_str().unwrap());
    check(patch(&section_path).json(&json!({"isArchived":true})), 200).await;
    assert_eq!(
        body(get(&in_section_path), 200).await["task"]["checked"],
        true
    );
    check(patch(&section_path).json(&json!({"isArchived":false})), 200).await;
    check(delete(&section_path), 200).await;
    check(patch(&project_path).json(&json!({"isArchived":true})), 200).await;
    check(
        post("/sections").json(&json!({"name":"Blocked","projectId":sub_id})),
        400,
    )
    .await;
    check(patch(&project_path).json(&json!({"isArchived":false})), 200).await;
    let saved_view=body(web(Method::PUT,"/view-options").json(&json!({"viewKey":format!("project:{sub_id}"),"groupedBy":"label","sortedBy":"priority","sortOrder":"desc","priority":3,"showCompleted":false,"label":"favorite"})),200).await;
    assert_eq!(saved_view["viewOptions"]["sortOrder"], "desc");
    check(delete(&sub_path), 200).await;
    let make = json!({"projectId":project_id,"content":"  Direct task  ","clientRequestId":"web-create-1"});
    let created = body(post("").json(&make), 201).await;
    assert_eq!(created["task"]["content"], "Direct task");
    assert_eq!(body(post("").json(&make), 200).await, created);
    let id = created["task"]["id"].as_str().unwrap();
    let path = format!("/{id}");
    check(
        patch("/30000000-0000-4000-8000-000000000002")
            .json(&json!({"content":"not mine","expectedVersion":1})),
        404,
    )
    .await;
    assert_eq!(
        body(patch(&path).json(&json!({"priority":4})), 200).await["task"]["priority"],
        4
    );
    assert_eq!(
        body(get(&format!("{path}/comments")), 200).await["todoist"],
        "not_connected"
    );
    assert_eq!(
        body(
            post(&format!("{path}/comments"))
                .json(&json!({"content":"x","phase":"save","accountId":"forged"})),
            409
        )
        .await["code"],
        "todoist_not_connected"
    );
    assert_eq!(
        body(patch("/karma").json(&json!({"dailyGoal":2})), 409).await["code"],
        "not_connected"
    );
    let copy = body(
        post(&format!("{path}/duplicate")).json(&json!({"clientRequestId":"web-copy-1"})),
        201,
    )
    .await;
    let copied = copy["task"]["id"].as_str().unwrap();
    assert_ne!(copied, id);
    check(
        post("/reorder").json(&json!({"taskIds":[copied,id,copied]})),
        200,
    )
    .await;
    check(
        post("/reschedule").json(&json!({"taskIds":[id],"today":"2026-01-02","date":null})),
        200,
    )
    .await;
    let bulk = body(
        post("/bulk").json(&json!({"taskIds":[copied],"action":"priority","priority":3})),
        200,
    )
    .await;
    assert_eq!(bulk["done"], 1);
    assert!(bulk.get("writes").is_none());
    let closed = body(post(&format!("{path}/close")), 200).await;
    assert_eq!(closed["task"]["checked"], true);
    let completion = closed["completion"]["id"].as_str().unwrap();
    assert_eq!(
        body(post(&format!("/completions/{completion}/undo")), 200).await["task"]["checked"],
        false
    );
    check(post(&format!("{path}/close")), 200).await;
    assert_eq!(
        body(post(&format!("{path}/reopen")), 200).await["task"]["checked"],
        false
    );
    check(delete(&path), 200).await;
    check(delete(&format!("/{copied}")), 200).await;
    check(delete(&project_path), 200).await;
    let inbox = body(
        post("").json(&json!({
            "content":"Inbox task","labels":["Home","home"],
            "due":{"date":"2026-02-28","time":"09:30:15","timezone":"America/Toronto"},
            "deadline":{"date":"2026-03-01"},"duration":{"amount":30,"unit":"minute"}
        })),
        201,
    )
    .await;
    let parent = inbox["task"]["id"].as_str().unwrap();
    assert_eq!(inbox["task"]["due"]["time"], "09:30");
    assert_eq!(inbox["task"]["labels"], json!(["Home"]));
    let child = body(
        post("").json(&json!({"content":"Nested","parentTaskId":parent})),
        201,
    )
    .await;
    let child_id = child["task"]["id"].as_str().unwrap();
    assert_eq!(child["task"]["projectId"], inbox["task"]["projectId"]);
    let parent_path = format!("/{parent}");
    check(
        patch(&parent_path).json(&json!({"expectedVersion":5,"priority":3})),
        409,
    )
    .await;
    check(
        patch(&parent_path).json(&json!({"parentTaskId":child_id})),
        400,
    )
    .await;
    check(
        patch(&parent_path).json(&json!({"projectId":"10000000-0000-4000-8000-000000000002"})),
        404,
    )
    .await;
    let closed = body(
        post(&format!("{parent_path}/close")).json(&json!({"expectedVersion":1})),
        200,
    )
    .await;
    assert_eq!(closed["task"]["subtasks"], json!({"total":1,"done":1}));
    assert_eq!(closed["completion"]["due"]["string"], "2026-02-28 09:30");
    let reopened = body(
        patch(&format!("/{child_id}")).json(&json!({"checked":false})),
        200,
    )
    .await;
    assert_eq!(reopened["task"]["checked"], false);
    assert_eq!(body(get(&parent_path), 200).await["task"]["checked"], false);
    check(delete(&parent_path), 200).await;
    // Recurrences are saved and advanced on the direct writer.
    let repeat = json!({"content":"Do this again","due":{"string":"every day","date":"2026-01-12"},"today":"2026-01-12","clientRequestId":"direct-repeat","userId":"auth-linked"});
    let first = body(post("").json(&repeat), 201).await;
    assert_eq!(first["task"]["due"]["isRecurring"], true);
    let repeated = first["task"]["id"].as_str().unwrap();
    let repeat_path = format!("/{repeated}");
    assert_eq!(
        body(post("").json(&repeat), 200).await["task"]["id"],
        repeated
    );
    let closed = body(
        post(&format!("{repeat_path}/close")).json(&json!({"today":"2026-01-12","now":"17:00"})),
        200,
    )
    .await;
    assert_eq!(closed["task"]["checked"], false);
    assert_eq!(closed["task"]["due"]["date"], "2026-01-13");
    assert_eq!(closed["completion"]["due"]["date"], "2026-01-12");
    assert_eq!(closed["completion"]["nextDue"]["date"], "2026-01-13");
    assert_eq!(closed["completion"]["closed"], false);
    check(
        post(&format!("{repeat_path}/close")).json(&json!({"expectedVersion":1})),
        409,
    )
    .await;
    let saved=body(post("").json(&json!({"content":"Month end","due":{"string":"monthly at 9am for 3 months"},"today":"2026-01-31"})),201).await;
    let end_path = format!("/{}", saved["task"]["id"].as_str().unwrap());
    for (day, next) in [("2026-01-31", "2026-02-28"), ("2026-02-28", "2026-03-31")] {
        let step = body(
            post(&format!("{end_path}/close")).json(&json!({"today":day})),
            200,
        )
        .await;
        assert_eq!(step["task"]["due"]["date"], next);
        assert_eq!(step["task"]["due"]["time"], "09:00");
    }
    let ended = body(
        post(&format!("{end_path}/close")).json(&json!({"today":"2026-03-31"})),
        200,
    )
    .await;
    assert_eq!(ended["completion"]["closed"], true);
    check(delete(&end_path), 200).await;
    let edited = body(
        patch(&repeat_path)
            .json(&json!({"due":{"date":"2026-01-14","string":"weekly"},"today":"2026-01-13"})),
        200,
    )
    .await;
    assert_eq!(edited["task"]["due"]["isRecurring"], true);
    check(
        post("/bulk").json(&json!({"taskIds":[repeated],"action":"labels"})),
        400,
    )
    .await;
    let labels=body(post("/bulk").json(&json!({"taskIds":[repeated.to_ascii_uppercase(),repeated],"action":"labels","addLabels":["Routine"],"userId":"auth-linked"})),200).await;
    assert_eq!(labels["done"], 1);
    assert_eq!(
        body(get(&repeat_path), 200).await["task"]["labels"],
        json!(["Routine"])
    );
    let bulk =
        json!({"taskIds":[repeated],"action":"duplicate","clientRequestId":"direct-copy-batch"});
    assert_eq!(body(post("/bulk").json(&bulk), 200).await["done"], 1);
    check(post("/bulk").json(&bulk), 200).await;
    check(delete(&repeat_path), 200).await;
    let filter = body(
        post("/filters")
            .json(&json!({"name":"Saved expression","query":"due before: next monday"})),
        201,
    )
    .await;
    let path = format!("/filters/{}", filter["filter"]["id"].as_str().unwrap());
    check(
        patch(&path).json(&json!({"query":"due before: june 10 2027","expectedVersion":1})),
        200,
    )
    .await;
    let page = body(get(&format!("{path}/tasks?today=2026-03-01")), 200).await;
    assert!(page["error"].is_null());
    assert_eq!(page["filter"]["query"], "due before: june 10 2027");
    check(delete(&path), 200).await;
    linked(client).await
}
async fn linked(client: &Client) -> String {
    let login = check(
        client
            .post(format!("{URL}/api/auth/sign-in/email"))
            .header("origin", ORIGIN)
            .json(&json!({"email":"auth-linked@example.test","password":"Café parity 42"})),
        200,
    )
    .await;
    let cookie = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.contains("HttpOnly; SameSite=Lax; Secure"))
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let web = |method: Method, path: &str| {
        client
            .request(method, format!("{URL}/api/tasks{path}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    let id = "/30000000-0000-4000-8000-000000000003";
    let project = "10000000-0000-4000-8000-000000000003";
    check(web(Method::GET, "/changes"), 200).await;
    // The synthetic access token cannot be decrypted. Serve the last synced copy.
    let thread = body(web(Method::GET, &format!("{id}/comments")), 200).await;
    assert_eq!(thread["todoist"], "ready");
    assert!(thread["notice"].as_str().unwrap().contains("last sync"));
    assert_eq!(thread["comments"][0]["content"], "Example comment");
    assert!(!thread.to_string().contains("remote-1"));
    let reader = sqlx::PgPool::connect(&super::database("reader", "READER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let lookup = include_str!("../../src/public/task_routes/history.sql");
    for owner in ["auth-linked", "auth-parity"] {
        let rows=sqlx::query_scalar::<_,Value>(lookup).bind(owner).bind(json!([{"task":"remote-1","event":"task:completed","at":"2026-01-01T00:00:00.000Z"},{"task":"missing"}])).fetch_all(&reader).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["id"].is_string(), owner == "auth-linked");
        assert!(rows[1]["id"].is_null());
    }
    reader.close().await;
    let local = body(
        web(Method::GET, &format!("/history?projectId={project}")),
        200,
    )
    .await;
    assert_eq!(local["source"], "kamille");
    assert_eq!(local["notice"], Value::Null);
    check(web(Method::GET, "/history?events=project:joined"), 503).await;
    let bad = body(
        web(Method::PATCH, id).json(&json!({"labels":["First","Second"]})),
        403,
    )
    .await;
    assert_eq!(bad["error"], "Your Todoist plan allows 1 label on a task.");
    let saved = body(
        web(Method::PATCH, id).json(&json!({"content":"Changed","expectedVersion":1})),
        200,
    )
    .await;
    assert_eq!(saved["task"]["commentCount"], 1);
    assert_eq!(saved["task"]["version"], 2);
    let duplicate = json!({"projectId":project,"content":"Second"});
    check(web(Method::POST, "").json(&duplicate), 403).await;
    check(web(Method::POST, &format!("{id}/close")), 200).await;
    check(web(Method::POST, "").json(&duplicate), 201).await;
    check(web(Method::DELETE, id), 200).await;
    check(
        web(Method::POST, "/projects").json(&json!({"name":"Allowed"})),
        201,
    )
    .await;
    check(
        web(Method::POST, "/projects").json(&json!({"name":"Over limit"})),
        403,
    )
    .await;
    check(
        web(Method::POST, "/sections").json(&json!({"name":"Allowed","projectId":project})),
        201,
    )
    .await;
    check(
        web(Method::POST, "/sections").json(&json!({"name":"Over limit","projectId":project})),
        403,
    )
    .await;
    let goals = |method| {
        client
            .request(method, format!("{URL}/api/weekly-goals?timeZone=UTC"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    let stats = body(goals(Method::GET), 200).await;
    assert_eq!(stats["goals"]["tasks"]["source"], "todoist");
    assert_eq!(stats["goals"]["tasks"]["target"], 15);
    assert_eq!(stats["goals"]["tasks"]["count"], 9);
    assert_eq!(stats["goals"]["tasks"]["filling"], false);
    check(
        goals(Method::PATCH).json(&json!({"goal":"tasks","target":0})),
        400,
    )
    .await;
    let off = body(
        goals(Method::PATCH).json(&json!({"goal":"tasks","on":false})),
        200,
    )
    .await;
    assert_eq!(off["goals"]["tasks"]["on"], false);
    assert_eq!(off["goals"]["tasks"]["count"], 9);
    cookie.to_owned()
}
