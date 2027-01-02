use super::*;
use axum::{
    Form, Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_round_trip() {
    let port = std::env::var("PROBE_PG_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let password = std::env::var("PROBE_PG_PASSWORD").unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_todoist"
    ))
    .await
    .unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let out = log.clone();
    let sync = post(move |Form(form): Form<HashMap<String, String>>| {
        let out = out.clone();
        async move {
            if let Some(cmd) = form.get("commands") {
                let batch: Value = serde_json::from_str(cmd).unwrap();
                assert_eq!(batch[0]["type"], "project_add");
                let mut sent = out.lock().unwrap();
                sent.push(batch.clone());
                if sent.len() == 1 {
                    return Err(StatusCode::BAD_GATEWAY);
                }
                assert_eq!(sent[0], batch);
                return Ok(Json(
                    json!({"sync_status":{text(&batch[0]["uuid"]).unwrap():"ok"},"temp_id_mapping":{text(&batch[0]["temp_id"]).unwrap():"rp"}}),
                ));
            }
            if form["sync_token"] == "*" {
                return Ok(Json(
                    json!({"sync_token":"after","full_sync":true,"user":{"id":300},"projects":[{"id":"in","inbox_project":true,"name":"Inbox"}],
 "sections":[],"labels":[],"items":[{"id":"t","content":"item","project_id":"in","due":{"date":"2026-12-01T17:30:00Z","timezone":"America/New_York"}},
 {"id":"s","content":"summer","project_id":"in","due":{"date":"2026-07-01T22:30:00Z","timezone":"CET"}}],
 "filters":[],"notes":[{"id":"n","item_id":"t","content":"note"}],"view_options":[{"view_type":"today","sorted_by":"priority","sort_order":"desc"}]}),
                ));
            }
            assert_eq!(form["sync_token"], "after");
            Ok(Json(json!({"sync_token":"next","full_sync":false})))
        }
    });
    let app = Router::new().route("/api/v1/sync", sync).route(
        "/api/v1/tasks/completed/stats",
        get(|| async { Json(json!({"karma":500,"goals":{"weekly_goal":12}})) }),
    );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let service = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    for n in 0..2 {
        let g = start(&db, "td-sync", "scheduled").await.unwrap().unwrap();
        assert_eq!(g["cursor"]["pendingPush"].is_object(), n == 1);
        let mut run = Run::new(&db, "td-sync", g).unwrap();
        run.http.fixture(url.clone());
        let result = run.execute("scheduled").await;
        assert_eq!(result.is_ok(), n == 1);
    }
    assert_eq!(log.lock().unwrap().len(), 2);
    service.abort()
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_refresh_by_a_sync_job() {
    let port = std::env::var("PROBE_PG_PORT").unwrap();
    let password = std::env::var("PROBE_PG_PASSWORD").unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{password}@127.0.0.1:{port}/km_refresh"
    ))
    .await
    .unwrap();
    let calls = Arc::new(Mutex::new(0));
    let seen = calls.clone();
    // The first answer waits until the account has been used.
    let (used, answer) = tokio::sync::watch::channel(false);
    let app = Router::new().route(
        "/oauth/access_token",
        post(move || {
            let n = {
                let mut calls = seen.lock().unwrap();
                *calls += 1;
                *calls
            };
            let mut answer = answer.clone();
            async move {
                answer.wait_for(|used| *used).await.unwrap();
                if n == 1 {
                    let token =
                        json!({"access_token":"new","refresh_token":"next","expires_in":3600});
                    (StatusCode::OK, Json(token))
                } else {
                    (
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error":"invalid_grant"})),
                    )
                }
            }
        }),
    );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let service = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let grant = start(&db, "job", "scheduled").await.unwrap().unwrap();
    let mut run = Run::new(&db, "job", grant).unwrap();
    run.http.fixture(url);

    // Two refreshes send one request. The account stays unlocked meanwhile.
    let other = async {
        while *calls.lock().unwrap() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let step = run.once("views", json!({}));
        let step = tokio::time::timeout(Duration::from_secs(15), step);
        step.await.expect("the account is locked").unwrap();
        used.send(true).unwrap();
    };
    let (one, two, ()) = tokio::join!(run.access(None), run.access(None), other);
    let (token, iv) = one.unwrap();
    assert_eq!(token, "new");
    assert_eq!(two.unwrap(), (token.clone(), iv.clone()));
    assert_eq!(run.access(None).await.unwrap(), (token, iv.clone()));
    assert_eq!(*calls.lock().unwrap(), 1);

    // A refusal still ends the run and asks for a new connection.
    assert!(run.access(Some(&iv)).await.is_err());
    assert_eq!(*calls.lock().unwrap(), 2);
    assert!(start(&db, "job", "scheduled").await.unwrap().is_none());
    service.abort()
}

/// What the local Todoist got, and its next answers.
#[derive(Default)]
struct Service {
    /// A batch of commands, or null for a read.
    seen: Vec<Value>,
    down: bool,
    /// The status of a command, by the start of its type.
    refuse: Option<(&'static str, u16)>,
    /// What changed there, for the next read, and everything it has.
    news: Value,
    all: Value,
}
async fn answer(
    State(service): State<Arc<Mutex<Service>>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let mut service = service.lock().unwrap();
    let Some(commands) = form.get("commands") else {
        service.seen.push(Value::Null);
        let mut data = std::mem::take(&mut service.news);
        if form["sync_token"] == "*" {
            // A full read has only the open tasks.
            data = service.all.clone();
            let items = data["items"].as_array_mut().unwrap();
            items.retain(|item| item["checked"] != true && item["is_deleted"] != true);
        }
        if data.is_null() {
            data = json!({"full_sync":false});
        }
        data["sync_token"] = json!("next");
        return Ok(Json(data));
    };
    let batch: Value = serde_json::from_str(commands).unwrap();
    service.seen.push(batch.clone());
    if service.down {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let (mut status, mut ids) = (json!({}), json!({}));
    for cmd in array(&batch) {
        let refused = service
            .refuse
            .filter(|(start, _)| text(&cmd["type"]).unwrap().starts_with(start));
        status[text(&cmd["uuid"]).unwrap()] =
            refused.map_or(json!("ok"), |(_, code)| json!({"http_code":code}));
        if let Some(temp) = text(&cmd["temp_id"]) {
            ids[temp] = json!(format!("made-{temp}"));
        }
    }
    Ok(Json(json!({"sync_status":status,"temp_id_mapping":ids})))
}
struct Account {
    owner: PgPool,
    worker: PgPool,
    user: &'static str,
    url: String,
    service: Arc<Mutex<Service>>,
}
impl Account {
    async fn new(user: &'static str) -> Self {
        let password = std::env::var("PROBE_PG_PASSWORD").unwrap();
        let port = std::env::var("PROBE_PG_PORT").unwrap();
        let worker =
            format!("postgres://km_test_worker:{password}@127.0.0.1:{port}/km_todoist_old");
        let service = Arc::new(Mutex::new(Service::default()));
        let app = Router::new()
            .route("/api/v1/sync", post(answer))
            .with_state(service.clone());
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", socket.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        // The socket of the disposable cluster.
        let owner = sqlx::postgres::PgConnectOptions::new().database("km_todoist_old");
        let account = Self {
            owner: PgPool::connect_with(owner).await.unwrap(),
            worker: PgPool::connect(&worker).await.unwrap(),
            user,
            url,
            service,
        };
        // Everything is the same on both sides.
        account.service.lock().unwrap().all = json!({"full_sync":true,"user":{"id":300},
 "projects":[{"id":"in","inbox_project":true,"name":"Inbox"},{"id":"shed","name":"Shed"}],"sections":[],"labels":[],"filters":[],"notes":[],"view_options":[],
 "items":[{"id":"4","content":"Rake","project_id":"shed"},{"id":"8","content":"Mail","project_id":"in"},{"id":"9","content":"Junk","project_id":"in"},{"id":"1","content":"One","project_id":"in"},{"id":"2","content":"Two","project_id":"in"},
 {"id":"3","content":"Water","project_id":"in","due":{"date":"2026-12-01","string":"every day","is_recurring":true}}]});
        assert!(account.sync().await.is_ok());
        assert_eq!(account.seen(), [Value::Null]);
        account
    }
    async fn sync(&self) -> Result<Value, ()> {
        let grant = start(&self.worker, self.user, "push").await?.ok_or(())?;
        let mut run = Run::new(&self.worker, self.user, grant)?;
        run.http.fixture(self.url.clone());
        run.execute("push").await
    }
    fn seen(&self) -> Vec<Value> {
        std::mem::take(&mut self.service.lock().unwrap().seen)
    }
    async fn sql(&self, statement: &str) {
        let done = sqlx::query(statement).bind(self.user);
        assert_ne!(
            done.execute(&self.owner).await.unwrap().rows_affected(),
            0,
            "{statement}"
        );
    }
    async fn value(&self, query: &str) -> Value {
        let value = sqlx::query_scalar(query).bind(self.user);
        value.fetch_one(&self.owner).await.unwrap()
    }
    /// The saved batch and the changes in it are this old.
    async fn age(&self, days: i32) {
        self.sql(&format!("UPDATE public.integration_sync_state SET cursor=jsonb_set(cursor,'{{pendingPush,plannedAt}}',to_jsonb(now()-interval '{days} days')) WHERE cursor ? 'pendingPush' AND account_id=(SELECT id FROM public.integration_accounts WHERE user_id=$1)")).await;
        for table in ["tasks", "task_projects"] {
            self.sql(&format!("UPDATE public.{table} SET updated_at=now()-interval '{days} days',created_at=now()-interval '{days} days' WHERE user_id=$1")).await;
        }
    }
    /// What the sync history says of the last sync.
    async fn history(&self) -> Value {
        self.value("SELECT jsonb_build_object('status',status,'sent',(SELECT jsonb_object_agg(c->>'kind',c->'sent') FROM jsonb_array_elements(changes) c WHERE c->>'sent'<>'0'),'unsent',(SELECT jsonb_object_agg(c->>'kind',c->'sendFailed') FROM jsonb_array_elements(changes) c WHERE c->>'sendFailed'<>'0')) FROM public.kamille_api_sync_history WHERE user_id=$1 ORDER BY started_at DESC LIMIT 1").await
    }
}
fn kinds(batch: &Value) -> Vec<&str> {
    array(batch)
        .iter()
        .map(|cmd| text(&cmd["type"]).unwrap())
        .collect()
}

#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_old_changes() {
    let late = Account::new("td-late").await;
    late.sql("UPDATE public.tasks SET content=content||' here',version=version+1,updated_at=now() WHERE user_id=$1 AND content IN ('One','Two')").await;
    late.sql("INSERT INTO public.task_projects(user_id,name,created_at,updated_at) VALUES($1,'Garden',now(),now())").await;
    let task = "INSERT INTO public.tasks(user_id,project_id,content,created_at,updated_at) SELECT user_id,id,CASE name WHEN 'Garden' THEN 'Plant' ELSE 'Paint' END,now(),now() FROM public.task_projects WHERE user_id=$1 AND name=";
    late.sql(&format!("{task}'Garden'")).await;
    late.sql("INSERT INTO public.task_completions(user_id,task_id,content,completed_at,due_date,due_string,next_due_date,closed,created_at) SELECT user_id,id,content,clock_timestamp(),due_date,due_string,'2026-12-02',false,clock_timestamp() FROM public.tasks WHERE user_id=$1 AND content='Water'").await;
    late.sql("UPDATE public.tasks SET due_date='2026-12-02',version=version+1,updated_at=now() WHERE user_id=$1 AND content='Water'").await;
    late.service.lock().unwrap().down = true;
    assert!(late.sync().await.is_err());
    let first = late.seen();
    // What an item belongs to goes first.
    let mut sent = kinds(&first[1]);
    assert_eq!(sent[0], "project_add");
    sent.sort();
    let changes = ["item_add", "item_close", "item_update", "item_update"];
    assert_eq!(sent, [&changes[..], &["project_add"]].concat());
    // Nothing else happens until Todoist has answered.
    assert!(late.sync().await.is_err());
    assert_eq!(late.seen(), [first[1].clone()]);

    // Two weeks later. Todoist had the new project and the completion, but not the
    // rest, and "Two" has another name there since. There is a newer project here.
    late.age(14).await;
    late.sql("INSERT INTO public.task_projects(user_id,name,created_at,updated_at) VALUES($1,'House',now(),now())").await;
    late.sql(&format!("{task}'House'")).await;
    let sent_at = chrono::Utc::now() - chrono::Duration::days(14) + chrono::Duration::seconds(5);
    let later = chrono::Utc::now() - chrono::Duration::days(3);
    {
        let mut service = late.service.lock().unwrap();
        service.down = false;
        service.news = json!({"full_sync":false,"projects":[{"id":"garden","name":"Garden","updated_at":sent_at}],"items":[
 {"id":"2","content":"Two there","project_id":"in","updated_at":later},
 {"id":"3","content":"Water","project_id":"in","updated_at":sent_at,"due":{"date":"2026-12-03","string":"every day","is_recurring":true}}]});
    }
    let result = late.sync().await.unwrap();
    assert_eq!(result["pushFailed"], 1);
    let seen = late.seen();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].is_null(), "the old batch is not sent again");
    let mut sent = kinds(&seen[1]);
    assert_eq!(sent[0], "project_add");
    assert_eq!(seen[1][0]["args"]["name"], "House");
    sent.sort();
    assert_eq!(sent, ["item_add", "item_add", "item_update", "project_add"]);
    let command = |name: &str| {
        let found = array(&seen[1])
            .iter()
            .find(|cmd| cmd["args"]["content"] == name);
        found.unwrap().clone()
    };
    assert_eq!(command("One here")["args"]["id"], "1");
    assert_eq!(command("Plant")["args"]["project_id"], "garden");
    assert_eq!(
        command("Paint")["args"]["project_id"],
        seen[1][0]["temp_id"]
    );
    for cmd in array(&seen[1]) {
        assert!(
            array(&first[1])
                .iter()
                .all(|old| old["uuid"] != cmd["uuid"])
        );
    }
    let tasks = "SELECT jsonb_agg(content||coalesce(' '||due_date,'') ORDER BY content) FROM public.tasks WHERE user_id=$1 AND deleted_at IS NULL";
    assert_eq!(
        late.value(tasks).await,
        json!([
            "Junk",
            "Mail",
            "One here",
            "Paint",
            "Plant",
            "Rake",
            "Two there",
            "Water 2026-12-03"
        ])
    );
    assert_eq!(
        late.history().await,
        json!({"status":"done","sent":{"project":1,"task":3},"unsent":{"task":1}})
    );

    // All is sent, and the loss is told once.
    assert_eq!(late.sync().await.unwrap()["pushFailed"], 0);
    assert_eq!(late.seen(), [Value::Null]);
    assert_eq!(
        late.history().await,
        json!({"status":"done","sent":null,"unsent":null})
    );

    let early = Account::new("td-early").await;
    early.sql("UPDATE public.tasks SET content='One here',version=version+1,updated_at=now() WHERE user_id=$1 AND content='One'").await;
    early.service.lock().unwrap().down = true;
    assert!(early.sync().await.is_err());
    let first = early.seen();
    early.age(12).await;
    early.service.lock().unwrap().down = false;
    assert_eq!(early.sync().await.unwrap()["pushed"], 1);
    assert_eq!(early.seen(), [first[1].clone(), Value::Null]);

    // A change that Todoist refuses does not hold up the others.
    early.sql("INSERT INTO public.task_projects(user_id,name,created_at,updated_at) VALUES($1,'Many',now(),now())").await;
    early.sql("UPDATE public.tasks SET content='Two here',version=version+1,updated_at=now() WHERE user_id=$1 AND content='Two'").await;
    early.service.lock().unwrap().refuse = Some(("project_add", 403));
    let result = early.sync().await.unwrap();
    assert_eq!([&result["pushed"], &result["pushFailed"]], [1, 1]);
    assert_eq!(
        early.history().await,
        json!({"status":"done","sent":{"task":1},"unsent":{"project":1}})
    );
    for left in [1, 1, 0] {
        assert_eq!(early.sync().await.unwrap()["pushFailed"], left);
    }

    // Deleted on both sides.
    early.sql("UPDATE public.tasks SET deleted_at=now(),version=version+1,updated_at=now() WHERE user_id=$1 AND content='One here'").await;
    early.service.lock().unwrap().refuse = Some(("item_delete", 404));
    assert_eq!(early.sync().await.unwrap()["pushFailed"], 0);
    early.seen();
    assert!(early.sync().await.is_ok());
    assert_eq!(early.seen(), [Value::Null]);
}

/// The batch arrived and only the answer did not. The person went on here.
#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_old_changes_and_newer_ones() {
    let account = Account::new("td-newer").await;
    let edit = async |set: &str, content: &str| {
        account.sql(&format!("UPDATE public.tasks SET {set},version=version+1,updated_at=now() WHERE user_id=$1 AND content='{content}'")).await;
    };
    let add = async |content: &str, parent: &str| {
        account.sql(&format!("INSERT INTO public.tasks(user_id,project_id,parent_task_id,content,created_at,updated_at) SELECT user_id,project_id,id,'{content}',now(),now() FROM public.tasks WHERE user_id=$1 AND content='{parent}'")).await;
    };
    add("Call", "One").await;
    add("Call", "Two").await;
    edit("checked=true,completed_at=now()", "One").await;
    edit("priority=4", "Two").await;
    account.sql("INSERT INTO public.task_completions(user_id,task_id,content,completed_at,due_date,due_string,next_due_date,closed,created_at) SELECT user_id,id,content,clock_timestamp(),due_date,due_string,'2026-12-02',false,clock_timestamp() FROM public.tasks WHERE user_id=$1 AND content='Water'").await;
    edit("due_date='2026-12-02'", "Water").await;
    account.service.lock().unwrap().down = true;
    assert!(account.sync().await.is_err());
    account.age(14).await;
    account.seen();

    edit("checked=false,completed_at=NULL", "One").await;
    edit("priority=1", "Two").await;
    edit("description='Two glasses'", "Water").await;
    account.sql("UPDATE public.task_projects SET deleted_at=now()-interval '5 days',version=version+1,updated_at=now() WHERE user_id=$1 AND name='Shed'").await;
    account.sql("UPDATE public.tasks SET deleted_at=now()-interval '5 days',version=version+1,updated_at=now() WHERE user_id=$1 AND content='Rake'").await;
    let arrived = chrono::Utc::now() - chrono::Duration::days(14) + chrono::Duration::seconds(5);
    let later = chrono::Utc::now() - chrono::Duration::days(1);
    {
        let mut service = account.service.lock().unwrap();
        service.down = false;
        let items = json!([
 {"id":"1","content":"One","project_id":"in","checked":true,"completed_at":arrived,"updated_at":arrived},
 {"id":"2","content":"Two","project_id":"in","priority":4,"updated_at":arrived},
 {"id":"3","content":"Water","project_id":"in","updated_at":arrived,"due":{"date":"2026-12-03","string":"every day","is_recurring":true}},
 {"id":"5","content":"Call","project_id":"in","parent_id":"2","updated_at":arrived},
 {"id":"6","content":"Call","project_id":"in","parent_id":"1","updated_at":arrived},
 {"id":"7","content":"Shovel","project_id":"shed","updated_at":later},
 {"id":"8","content":"Mail","project_id":"in","checked":true,"completed_at":later,"updated_at":later},
 {"id":"9","is_deleted":true}]);
        service.news = json!({"full_sync":false,"items":items});
        // The project did not change, so only a full read has it.
        service.all["items"] = items;
        let rake = json!({"id":"4","content":"Rake","project_id":"shed"});
        service.all["items"].as_array_mut().unwrap().push(rake);
    }
    assert_eq!(account.sync().await.unwrap()["pushFailed"], 0);
    let seen = account.seen();
    assert_eq!(seen.len(), 3);
    assert!(seen[0].is_null() && seen[1].is_null());
    let mut sent: Vec<_> = array(&seen[2])
        .iter()
        .map(|cmd| format!("{} {}", text(&cmd["type"]).unwrap(), cmd["args"]))
        .collect();
    sent.sort();
    assert_eq!(
        sent,
        [
            r#"item_delete {"id":"4"}"#,
            r#"item_uncomplete {"id":"1"}"#,
            r#"item_update {"description":"Two glasses","id":"3"}"#,
            r#"item_update {"id":"2","priority":1}"#,
        ]
    );
    let tasks = account.value("SELECT jsonb_agg(concat_ws(' ',t.content,t.due_date,t.description,up.content,p.name) ORDER BY t.content,up.content) FROM public.tasks t JOIN public.task_projects p ON p.id=t.project_id AND p.deleted_at IS NULL LEFT JOIN public.tasks up ON up.id=t.parent_task_id WHERE t.user_id=$1 AND t.deleted_at IS NULL AND NOT t.checked");
    let list = tasks.await.to_string().replace("  ", " ");
    assert_eq!(
        list,
        r#"["Call One Inbox","Call Two Inbox","One Inbox","Shovel Shed","Two Inbox","Water 2026-12-03 Two glasses Inbox"]"#
    );
    let calls = "SELECT jsonb_object_agg(up.content,l.remote_id) FROM public.tasks t JOIN public.tasks up ON up.id=t.parent_task_id JOIN public.todoist_links l ON l.local_id=t.id WHERE t.user_id=$1";
    assert_eq!(account.value(calls).await, json!({"One":"6","Two":"5"}));

    // Both sides are the same now.
    assert_eq!(account.sync().await.unwrap()["pushed"], 0);
    assert_eq!(account.seen(), [Value::Null]);
}

/// Reading the same again leaves every stored row as it is.
#[tokio::test]
#[ignore = "temporary test database and local provider only"]
async fn todoist_old_changes_without_any() {
    let account = Account::new("td-same").await;
    let rows = "SELECT jsonb_agg(concat_ws(' ',name,id,version,mark) ORDER BY name,id) FROM (SELECT 'task' AS name,id,version,xmin::text AS mark,user_id FROM public.tasks UNION ALL SELECT 'project',id,version,xmin::text,user_id FROM public.task_projects UNION ALL SELECT 'link',id,local_version,xmin::text,user_id FROM public.todoist_links) all_rows WHERE user_id=$1";
    let changes = "SELECT to_jsonb(revision) FROM public.task_changes WHERE user_id=$1";
    let before = account.value(rows).await;
    assert_eq!(array(&before).len(), 6 + 2 + 8);
    let revision = account.value(changes).await;
    {
        let mut service = account.service.lock().unwrap();
        service.news = json!({"full_sync":false,"items":service.all["items"],"projects":service.all["projects"]});
    }
    let nothing = json!({"inserted":0,"updated":0,"deleted":0,"pushed":0,"pushFailed":0});
    assert_eq!(account.sync().await.unwrap(), nothing);
    assert_eq!(account.value(rows).await, before);
    assert_eq!(account.value(changes).await, revision);
    account.sql("UPDATE public.integration_sync_state SET cursor=cursor-'syncToken' WHERE account_id=(SELECT id FROM public.integration_accounts WHERE user_id=$1)").await;
    assert_eq!(account.sync().await.unwrap(), nothing);
    assert_eq!(account.value(rows).await, before);
    assert_eq!(account.seen(), [Value::Null, Value::Null]);

    // A completed task below one that Todoist shows nowhere does not stop the sync.
    {
        let mut service = account.service.lock().unwrap();
        let done =
            json!({"id":"20","content":"Done","project_id":"in","parent_id":"19","checked":true});
        let new = json!({"id":"21","content":"New","project_id":"in"});
        service.news = json!({"full_sync":false,"items":[done,new]});
        service.all["items"].as_array_mut().unwrap().push(new);
    }
    assert_eq!(account.sync().await.unwrap()["inserted"], 1);
    assert_eq!(account.seen(), [Value::Null, Value::Null]);
    assert_eq!(account.sync().await.unwrap(), nothing);
    assert_eq!(account.seen(), [Value::Null]);
}
