//! Every answer of the task routes that ask Todoist, whole, with what was asked of it:
//! comments, history, karma, the goals, and the limits of a plan. A stand-in on this
//! machine answers in its place, also with errors, late, or not at all.
use super::{
    Answers, Setup, URL,
    productivity::{Day, Step, note, note_weeks, prepare, send},
};
use crate::{
    client, database,
    direct_sharing::{Person, Way, body},
    start_behind,
};
use axum::{
    body::{Body, to_bytes},
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use reqwest::Method;
use ring::hmac;
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::net::TcpListener;

const FIXTURE: &str = include_str!("todoist_answers.sql");

/// How the stand-in answers the next request. Without one it answers as it should.
#[derive(Clone, Debug)]
enum Next {
    Usual,
    Status(u16),
    /// Too many requests, with `Retry-After`.
    Later(u16),
    /// Longer than any request waits.
    Never,
    Body(Value),
    /// The request works, and the command in it does not.
    Refused(u16),
    /// A sync saves something before the answer arrives.
    Meanwhile,
}

impl Next {
    fn says(&self) -> Value {
        match self {
            Self::Usual => json!("as it should"),
            Self::Status(code) => json!(format!("status {code}")),
            Self::Later(code) => json!(format!("status {code} with Retry-After")),
            Self::Never => json!("nothing"),
            Self::Body(body) => body.clone(),
            Self::Refused(code) => json!(format!("error {code} for the command")),
            Self::Meanwhile => json!("after a sync saved a comment"),
        }
    }
}

/// Todoist, as the server sees it. It is the proxy of the server, which in a build for
/// tests sends its requests to an address where nothing else would answer.
struct Todoist {
    asked: Mutex<Vec<Value>>,
    next: Mutex<VecDeque<Next>>,
    /// The requests for the weeks before the known ones, which the server sends after its
    /// own answer, and the status of the answers to them.
    earlier: Mutex<(Vec<Value>, u16)>,
    /// The comments that were added or changed here.
    notes: Mutex<HashMap<String, String>>,
    /// The comment that each command has added. A command that is repeated adds no other one.
    added: Mutex<HashMap<String, String>>,
    auth: PgPool,
    day: Mutex<Option<Day>>,
}

fn fields(encoded: &[u8]) -> Map<String, Value> {
    let pairs = url::form_urlencoded::parse(encoded);
    pairs
        .map(|(name, value)| {
            let parsed = matches!(&*name, "commands" | "object_event_types");
            let value = match serde_json::from_str(&value) {
                Ok(value) if parsed => value,
                _ => json!(value),
            };
            (name.into_owned(), value)
        })
        .collect()
}

async fn answer(State(todoist): State<Arc<Todoist>>, request: Request) -> Response {
    let (head, body) = request.into_parts();
    let sent = to_bytes(body, 1 << 20).await.unwrap();
    let Some(path) = head.uri.path().strip_prefix("/api.todoist.com/api/v1/") else {
        panic!("{} {} is not Todoist", head.method, head.uri);
    };
    let person = head.headers["authorization"].to_str().unwrap();
    let person = person.strip_prefix("Bearer access of ").unwrap().to_owned();
    let query = fields(head.uri.query().unwrap_or_default().as_bytes());
    let sent = match head.headers.get("content-type").map(|kind| kind.as_bytes()) {
        Some(b"application/json") => serde_json::from_slice(&sent).unwrap(),
        _ => Value::Object(fields(&sent)),
    };
    let asked = json!({
        "request": format!("{} {path}", head.method), "with the token of": person,
        "query": query, "sent": sent,
    });
    if query.get("limit") == Some(&json!("100")) {
        let mut earlier = todoist.earlier.lock().unwrap();
        earlier.0.push(asked);
        let status = axum::http::StatusCode::from_u16(earlier.1).unwrap();
        let day = todoist.day.lock().unwrap().clone().unwrap();
        // Once in one week, and in the week before it twice and once not after all.
        let done = |kind: &str, day: &str| {
            json!({"object_type":"item","object_id":"a","event_type":kind,
                "event_date":format!("{day}T12:00:00Z")})
        };
        let two = ["completed", "completed", "uncompleted"];
        let mut rows = two.map(|kind| done(kind, "MONDAY-40")).to_vec();
        rows.push(done("completed", "MONDAY-33"));
        rows.push(json!({"object_type":"note","event_type":"completed"}));
        let page = json!({ "results": rows }).to_string();
        return (status, day.fill(0, &page)).into_response();
    }
    todoist.asked.lock().unwrap().push(asked);
    let next = todoist.next.lock().unwrap().pop_front();
    let next = next.unwrap_or(Next::Usual);
    let status = |code: u16| axum::http::StatusCode::from_u16(code).unwrap();
    match next {
        Next::Usual => {}
        Next::Status(code) => return status(code).into_response(),
        Next::Later(code) => return (status(code), [("retry-after", "30")]).into_response(),
        Next::Never => {
            tokio::time::sleep(Duration::from_secs(60)).await;
            return status(200).into_response();
        }
        Next::Body(value) => return axum::Json(value).into_response(),
        Next::Refused(code) => {
            let id = sent["commands"][0]["uuid"].as_str().unwrap();
            let error = json!({"http_code":code,"error":"No"});
            return axum::Json(json!({"sync_status":{id:error}})).into_response();
        }
        Next::Meanwhile => {
            sqlx::query("SELECT productivity_test.meanwhile($1)")
                .bind(&person)
                .execute(&todoist.auth)
                .await
                .unwrap();
        }
    }
    let usual = todoist.usual(&head.method, path, &person, &query, &sent);
    usual.map_or_else(
        || Response::builder().status(204).body(Body::empty()).unwrap(),
        |body| axum::Json(body).into_response(),
    )
}

impl Todoist {
    fn note(&self, id: &str, content: &str) -> Value {
        json!({"id":id,"task_id":"task-1","content":content,"posted_uid":"person-1",
            "posted_at":"2026-03-04T10:00:00.000000Z","is_deleted":false,"file_attachment":null})
    }

    fn usual(
        &self,
        method: &Method,
        path: &str,
        person: &str,
        query: &Map<String, Value>,
        sent: &Value,
    ) -> Option<Value> {
        let page = query.get("cursor").and_then(Value::as_str);
        Some(match (method, path) {
            // A list with a second page, in which one comment was deleted.
            (&Method::GET, "comments") if person == "todoist-linked" => {
                match (&query["task_id"], page) {
                    (Value::String(task), None) if task == "task-1" => json!({"results":[
                    {"id":"note-1","task_id":"task-1","content":"Ask about the soil!","posted_uid":"person-1","posted_at":"2026-03-01T10:00:00Z"},
                    {"id":"note-2","task_id":"task-1","content":"See this","posted_uid":"person-9","posted_at":"2026-03-02T10:00:00Z",
                     "file_attachment":{"resource_type":"image","file_name":"bed.png","file_type":"image/png","file_url":"https://files.example.test/bed.png"}}],
                    "next_cursor":"more"}),
                    (Value::String(task), Some("more")) if task == "task-1" => json!({"results":[
                    {"id":"note-3","task_id":"task-1","is_deleted":true},
                    {"id":"note-5","item_id":"task-1","content":"From the phone","posted_uid":1,"posted_at":"2026-03-02T10:00:00Z"}],
                    "next_cursor":null}),
                    (Value::String(task), None) if task == "task-3" => json!({"results":[
                    {"id":"note-4","task_id":"task-3","content":"Before the snow","posted_uid":null,"posted_at":"2026-03-03T10:00:00Z",
                     "file_attachment":{"resource_type":"file","url":"javascript:never()"}},
                    {"id":"note-6","task_id":"task-3","content":"After the snow","posted_uid":"person-1","posted_at":"2026-03-03T11:00:00Z"}]}),
                    _ => json!({"results":[]}),
                }
            }
            (&Method::GET, "comments") => json!({"results":[]}),
            (&Method::POST, "sync") => {
                let command = &sent["commands"][0];
                let id = command["uuid"].as_str().unwrap();
                let mut reply = json!({"sync_status":{id:"ok"}});
                if command["type"] == "note_add" {
                    let mut notes = self.notes.lock().unwrap();
                    let mut added = self.added.lock().unwrap();
                    let note = added.entry(id.to_owned());
                    let note = note.or_insert_with(|| format!("new-{}", notes.len() + 1));
                    let content = command["args"]["content"].as_str().unwrap();
                    notes.insert(note.clone(), content.to_owned());
                    let temporary = command["temp_id"].as_str().unwrap();
                    reply["temp_id_mapping"] = json!({temporary:note});
                }
                reply
            }
            (_, "activities") => activities(query, page),
            (_, "tasks/completed/stats") => {
                let day = self.day.lock().unwrap().clone().unwrap();
                serde_json::from_str(&day.fill(0, &stats(person).to_string())).unwrap()
            }
            (&Method::GET, one) => {
                let id = one.strip_prefix("comments/").unwrap();
                self.note(id, &self.notes.lock().unwrap()[id])
            }
            (&Method::POST, one) => {
                let id = one.strip_prefix("comments/").unwrap();
                self.note(id, sent["content"].as_str().unwrap())
            }
            (&Method::DELETE, _) => return None,
            _ => panic!("{method} {path}"),
        })
    }
}

/// What happened in Todoist: two pages, or for one project more than fits on a page.
fn activities(query: &Map<String, Value>, page: Option<&str>) -> Value {
    if query.contains_key("parent_project_id") {
        let many = |n| {
            json!({"id":n,"object_type":"item","object_id":"task-3","event_type":"updated",
            "event_date":format!("2026-03-04T10:{:02}:00Z",59-n),"parent_project_id":"project-2",
            "extra_data":{"content":format!("Number {n}"),"last_content":"Before"}})
        };
        let rows: Vec<_> = (0..50).map(many).collect();
        return json!({"results":rows,"next_cursor":"page-2"});
    }
    let event = |id: Value, kind: &str, object: &str, what: &str, at: &str, extra: Value| {
        json!({"id":id,"object_type":kind,"object_id":object,"event_type":what,"event_date":at,
            "parent_project_id":"project-2","parent_item_id":"task-1","extra_data":extra})
    };
    let at = |n: u32| format!("2026-03-{:02}T10:00:00+02:00", 28 - n);
    if page == Some("page-2") {
        return json!({"results":[
            event(json!(20), "item", "task-1", "completed", &at(20), json!({"content":"Plant the bulbs"})),
            event(json!(21), "project", "project-3", "archived", &at(21), json!({"name":"Work"})),
        ]});
    }
    json!({"next_cursor":"page-2","results":[
        event(json!(1), "item", "task-1", "updated", &at(1), json!({"content":"Plant the bulbs","last_content":"Plant bulbs"})),
        event(json!("2"), "item", "task-3", "updated", &at(2), json!({"due_date":"2026-04-01","last_due_date":"2026-03-30"})),
        event(json!(3), "item", "task-3", "updated", &at(3), json!({"description":"With the big rake"})),
        event(json!(4), "item", "task-3", "updated", &at(4), json!({"description":"","last_description":"With the small rake"})),
        event(json!(5), "item", "task-4", "deleted", &at(5), json!({"content":"Dig a pond"})),
        event(json!(6), "note", "note-1", "added", &at(6), json!({"content":"Ask about the soil","parent_item_content":"Plant the bulbs"})),
        event(json!(7), "project", "project-2", "updated", &at(7), json!({"name":"Garden","last_name":"Yard","color":"green"})),
        event(json!(8), "project", "project-9", "shared", &at(8), json!({"name":"Ours","color":"plaid"})),
        event(Value::Null, "section", "section-1", "added", &at(9), json!({"name":"Beds","parent_project_name":"Gone"})),
        event(json!(10), "filter", "filter-1", "added", &at(10), json!({})),
        event(json!(11), "item", "task-3", "renumbered", &at(11), json!({})),
        event(json!(12), "item", "unknown", "moved", &at(12), json!({"content":"Not here","parent_project_name":"Garden","parent_project_color":"green"})),
    ]})
}

fn stats(person: &str) -> Value {
    // The goals count weeks, which start on a Monday. Todoist can start them on a Sunday.
    let weeks = if person == "todoist-goals" {
        json!([{"from":"MONDAY-1","to":"MONDAY+5","total_completed":21},
            {"from":"MONDAY-8","to":"MONDAY-2","total_completed":18}])
    } else {
        json!([{"from":"TODAY-6","to":"TODAY","total_completed":12,"items":[{"id":"project-2","completed":12}]}])
    };
    json!({"karma":2600.5,"karma_trend":"up","karma_last_update":3.2,"completed_count":330,
        "karma_graph_data":[{"date":"TODAY-3","karma_avg":2555},{"date":"TODAY-20","karma_avg":2301.6}],
        "karma_update_reasons":[{"time":"2026-03-05T10:00:00Z","new_karma":2600,"positive_karma":9,
            "negative_karma":-1.5,"positive_karma_reasons":[2],"negative_karma_reasons":[52]}],
        "days_items":[{"date":"TODAY","total_completed":6,"items":[{"id":"project-3","completed":5},{"id":77,"completed":1}]},
            {"date":"TODAY-1","total_completed":4,"items":[]}],
        "week_items":weeks,
        "goals":{"daily_goal":5,"weekly_goal":20,"ignore_days":[7,6,9],"vacation_mode":0,"karma_disabled":false,
            "current_daily_streak":{"count":4,"start":"TODAY-3","end":"TODAY"},
            "max_daily_streak":{"count":12,"start":"2026-01-01","end":"2026-01-12"},
            "current_weekly_streak":{"count":0,"start":"","end":""},
            "max_weekly_streak":{"count":4,"start":"2026-01-05","end":"2026-02-01"}}})
}

/// The stand-in, and a server that asks it. A paused one changes nothing.
async fn start(paused: bool) -> (Setup, Arc<Todoist>) {
    let auth = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let client = client();
    let todoist = Arc::new(Todoist {
        asked: Mutex::default(),
        next: Mutex::default(),
        earlier: Mutex::new((vec![], 200)),
        notes: Mutex::default(),
        added: Mutex::default(),
        auth: PgPool::connect(&auth).await.unwrap(),
        day: Mutex::default(),
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    let router = axum::Router::new()
        .fallback(answer)
        .with_state(todoist.clone());
    tokio::spawn(async { axum::serve(listener, router).await.unwrap() });
    let server = start_behind(&client, &auth, paused, Some(&proxy)).await;
    let setup = Setup {
        client,
        auth: todoist.auth.clone(),
        _server: server,
    };
    (setup, todoist)
}

/// A request, and how Todoist answers what the server asks for it.
type Ask = (Step, Vec<Next>);

async fn ask(answers: &mut Answers<'_>, todoist: &Todoist, people: &[&Person<'_>], asks: Vec<Ask>) {
    let day = todoist.day.lock().unwrap().clone().unwrap();
    for (step, next) in asks {
        for person in people {
            if !next.is_empty() {
                let situation: Value = next.iter().map(Next::says).collect();
                note(answers, "Todoist answers", situation);
            }
            *todoist.next.lock().unwrap() = next.clone().into();
            send(answers, &[person], &day, vec![step.clone()]).await;
            let asked = std::mem::take(&mut *todoist.asked.lock().unwrap());
            if !asked.is_empty() {
                note(answers, "Todoist was asked", json!(asked));
            }
            let noted = noted(&todoist.auth, person.id).await;
            if !noted.is_empty() {
                note(answers, "The worker gets", json!(noted));
            }
            let left = std::mem::take(&mut *todoist.next.lock().unwrap());
            assert!(
                left.is_empty(),
                "{} {} {} was asked too little: {left:?}",
                person.id,
                step.2,
                step.4
            );
        }
    }
}

/// What changes noted for the worker since the last look.
async fn noted(auth: &PgPool, person: &str) -> Vec<String> {
    sqlx::query_scalar("SELECT productivity_test.noted($1)")
        .bind(person)
        .fetch_all(auth)
        .await
        .unwrap()
}

/// What the database has of a person afterwards.
async fn left(answers: &mut Answers<'_>, auth: &PgPool, person: &Person<'_>) {
    let left = sqlx::query_scalar("SELECT productivity_test.left_by($1)")
        .bind(person.id)
        .fetch_one(auth)
        .await
        .unwrap();
    let mut left: Value = left;
    // These weeks are the ones of the goals, which have answers of their own.
    left.as_object_mut().unwrap().remove("week log");
    note(answers, &format!("{} has", person.id), left);
}

fn get(way: Way, path: &'static str) -> Ask {
    ((way, Method::GET, path, None, Value::Null), vec![])
}

/// What only reads, while Todoist answers as it should.
fn reads() -> Vec<Ask> {
    let web = |path| get(Way::Web, path);
    let app = |path| get(Way::App, path);
    vec![
        web("tasks?view=project&projectId=PROJECT102"),
        web("tasks/TASK101"),
        app("tasks/TASK101"),
        app("tasks/sync"),
        web("tasks/changes"),
        web("tasks/TASK101/comments"),
        app("tasks/TASK101/comments"),
        web("tasks/TASK102/comments"),
        app("tasks/TASK102/comments"),
        web("tasks/TASK103/comments"),
        web("tasks/TASK104/comments"),
        app("tasks/TASK104/comments"),
        web("tasks/TASK121/comments"),
        web("tasks/karma"),
        web("tasks/karma"),
        app("tasks/productivity"),
        web("tasks/karma?refresh=1"),
        app("tasks/productivity?refresh=true"),
        app("tasks/productivity?refresh=maybe"),
        web("tasks/history"),
        app("tasks/history"),
        web("tasks/history?projectId=PROJECT102"),
        app("tasks/history?projectId=PROJECT102"),
        web("tasks/history?projectId=PROJECT101"),
        app("tasks/history?projectId=PROJECT121"),
        web("tasks/history?cursor=t:page-2"),
        web("tasks/history?events=task:moved,comment:added,project:renamed"),
        web("tasks/history?since=2026-03-20T00:00:00.000Z&until=2026-03-26T00:00:00.000Z"),
        app("tasks/history?since=2026-03-20T00:00:00.000Z&until=2026-03-26T00:00:00.000Z"),
    ]
}

/// What only reads, while Todoist does not answer as it should.
fn failures() -> Vec<Ask> {
    use Next::{Body, Later, Meanwhile, Never, Status, Usual};
    let web = |path, next| (get(Way::Web, path).0, next);
    let app = |path, next| (get(Way::App, path).0, next);
    let comments = "tasks/TASK101/comments";
    let other = json!({"results":[{"id":"note-8","task_id":"task-3","content":"Not this task"}]});
    vec![
        web(comments, vec![Status(401)]),
        app(comments, vec![Status(401)]),
        web(comments, vec![Status(403)]),
        web(comments, vec![Later(429)]),
        app(comments, vec![Status(500)]),
        web(comments, vec![Usual, Status(502)]),
        web(comments, vec![Body(json!({"results":"none"}))]),
        web(comments, vec![Body(other)]),
        web(comments, vec![Never]),
        web(comments, vec![Meanwhile]),
        app(comments, vec![Usual, Meanwhile]),
        web(comments, vec![]),
        web("tasks/karma?refresh=1", vec![Status(401)]),
        app("tasks/productivity?refresh=true", vec![Status(401)]),
        web("tasks/karma?refresh=1", vec![Later(429)]),
        app(
            "tasks/productivity?refresh=true",
            vec![Body(json!({"karma":"much"}))],
        ),
        web("tasks/history", vec![Status(401)]),
        app("tasks/history", vec![Status(401)]),
        web("tasks/history", vec![Status(503)]),
        app("tasks/history", vec![Later(429)]),
        web("tasks/history", vec![Usual, Status(500)]),
        web("tasks/history", vec![Never]),
        web("tasks/history", vec![Usual, Never]),
    ]
}

/// Comments and goals, which are changed in Todoist first.
fn changes() -> Vec<Ask> {
    use Next::{Later, Never, Refused, Status, Usual};
    let web = |method: Method, path, sent, next| ((Way::Web, method, path, None, sent), next);
    let app =
        |method: Method, path, key, sent, next| ((Way::App, method, path, Some(key), sent), next);
    let (post, patch, delete) = (|| Method::POST, || Method::PATCH, || Method::DELETE);
    let text = |text: &str| json!({ "content": text });
    let (all, other) = ("tasks/TASK101/comments", "tasks/TASK101/comments/NOTE102");
    let mine = "tasks/TASK101/comments/NOTE101";
    let goals = "tasks/productivity/goals";
    let id = json!({"content":"Once","clientRequestId":"OWN1"});
    vec![
        web(post(), all, text("  Hello  "), vec![]),
        web(post(), all, text(" "), vec![]),
        web(post(), all, id, vec![]),
        web(
            post(),
            all,
            json!({"content":"Once","clientRequestId":"one"}),
            vec![],
        ),
        web(post(), "tasks/TASK102/comments", text("Too early"), vec![]),
        web(
            post(),
            "tasks/TASK121/comments",
            text("Somebody else's"),
            vec![],
        ),
        web(post(), all, text("Signed out"), vec![Status(401)]),
        web(post(), all, text("Refused"), vec![Refused(400)]),
        web(post(), all, text("Gone"), vec![Refused(404)]),
        web(post(), all, text("Broken"), vec![Refused(500)]),
        web(post(), all, text("Too often"), vec![Later(429)]),
        web(
            post(),
            all,
            text("Saved, but not read"),
            vec![Usual, Status(500)],
        ),
        web(post(), all, text("Too slow"), vec![Never]),
        app(post(), all, 1, text("From the app"), vec![]),
        app(post(), all, 1, text("From the app"), vec![]),
        app(post(), all, 1, text("Another"), vec![]),
        app(post(), all, 2, text("Refused"), vec![Refused(422)]),
        app(post(), all, 2, text("Refused"), vec![]),
        app(post(), all, 3, text("Signed out"), vec![Status(401)]),
        app(post(), all, 4, text(""), vec![]),
        web(patch(), mine, text("Changed"), vec![]),
        web(patch(), mine, text("Changed"), vec![]),
        web(patch(), mine, text("Offline"), vec![Status(500)]),
        web(patch(), mine, text("Refused"), vec![Status(400)]),
        web(patch(), other, text("Not mine"), vec![]),
        web(
            patch(),
            "tasks/TASK103/comments/NOTE101",
            text("Another task"),
            vec![],
        ),
        app(patch(), mine, 5, text("Changed again"), vec![]),
        app(patch(), mine, 5, text("Changed again"), vec![]),
        app(patch(), other, 6, text("Not mine"), vec![]),
        app(
            patch(),
            "tasks/TASK103/comments/NOTE105",
            7,
            text("Gone by now"),
            vec![Status(404)],
        ),
        web(delete(), other, Value::Null, vec![]),
        web(
            delete(),
            "tasks/TASK103/comments/NOTE104",
            Value::Null,
            vec![Status(500)],
        ),
        web(
            delete(),
            "tasks/TASK103/comments/NOTE104",
            Value::Null,
            vec![Status(400)],
        ),
        web(
            delete(),
            "tasks/TASK103/comments/NOTE104",
            Value::Null,
            vec![Status(404)],
        ),
        web(
            delete(),
            "tasks/TASK103/comments/NOTE104",
            Value::Null,
            vec![],
        ),
        app(delete(), mine, 8, Value::Null, vec![Status(500)]),
        app(delete(), mine, 8, Value::Null, vec![]),
        app(delete(), mine, 8, Value::Null, vec![]),
        app(delete(), other, 14, Value::Null, vec![]),
        // The goals of a day and a week, and what else Todoist keeps with them
        web(
            patch(),
            "tasks/karma",
            json!({"dailyGoal":7,"weeklyGoal":30,"daysOff":[7],"vacationMode":true,"karmaDisabled":true}),
            vec![],
        ),
        web(patch(), "tasks/karma", json!({}), vec![]),
        web(patch(), "tasks/karma", json!({"dailyGoal":-1}), vec![]),
        web(
            patch(),
            "tasks/karma",
            json!({"dailyGoal":7}),
            vec![Refused(400)],
        ),
        web(
            patch(),
            "tasks/karma",
            json!({"dailyGoal":7}),
            vec![Status(401)],
        ),
        web(
            patch(),
            "tasks/karma",
            json!({"dailyGoal":7}),
            vec![Later(429)],
        ),
        web(
            patch(),
            "tasks/karma",
            json!({"dailyGoal":7}),
            vec![Usual, Status(500)],
        ),
        app(
            patch(),
            goals,
            9,
            json!({"daily":7,"weekly":30,"daysOff":[1,2],"isOnVacation":false,"isKarmaEnabled":true}),
            vec![],
        ),
        app(
            patch(),
            goals,
            9,
            json!({"daily":7,"weekly":30,"daysOff":[1,2],"isOnVacation":false,"isKarmaEnabled":true}),
            vec![],
        ),
        app(patch(), goals, 9, json!({"daily":8}), vec![]),
        app(patch(), goals, 10, json!({"daily":"many"}), vec![]),
        app(patch(), goals, 11, json!({"daily":7}), vec![Refused(400)]),
        app(patch(), goals, 12, json!({"daily":7}), vec![Status(401)]),
        app(patch(), goals, 13, json!({"daily":7}), vec![Status(500)]),
    ]
}

/// Comments that Todoist confirms and then does not show.
fn unread() -> Vec<Ask> {
    use Next::{Body, Never, Status, Usual};
    let gone = || {
        let sent = json!({"content":"Deleted since","clientRequestId":"OWN2"});
        (Way::Web, Method::POST, "tasks/TASK103/comments", None, sent)
    };
    let slow = || {
        let sent = json!({"content":"Not there yet","clientRequestId":"OWN3"});
        (Way::Web, Method::POST, "tasks/TASK103/comments", None, sent)
    };
    let found = |id: &str, text: &str| {
        Body(
            json!({"id":id,"task_id":"task-3","posted_uid":"person-1","content":text,
            "posted_at":"2026-03-04T10:00:00Z"}),
        )
    };
    let post = |key: Option<u32>, text, next| {
        let way = if key.is_some() { Way::App } else { Way::Web };
        let sent = json!({ "content": text });
        let path = "tasks/TASK103/comments";
        ((way, Method::POST, path, key, sent), next)
    };
    vec![
        post(None, "Saved, and read too late", vec![Usual, Never]),
        post(
            None,
            "Saved, and something else read",
            vec![Usual, Body(json!({"id":"another"}))],
        ),
        post(None, "Saved, and not there yet", vec![Usual, Status(404)]),
        post(
            Some(31),
            "Saved for the app, but not read",
            vec![Usual, Status(500)],
        ),
        post(Some(31), "Saved for the app, but not read", vec![]),
        // The first answer got lost. Somebody deletes the comment in Todoist before the repeat.
        (gone(), vec![Status(500)]),
        (gone(), vec![Usual, Status(404)]),
        post(Some(32), "Deleted since", vec![Status(500)]),
        post(Some(32), "Deleted since", vec![Usual, Status(404)]),
        post(
            Some(33),
            "Deleted at once",
            vec![Usual, Body(json!({"is_deleted":true}))],
        ),
        // Todoist's own version of one of these, and none of the others
        (
            get(Way::Web, "tasks/TASK103/comments").0,
            vec![Body(json!({"results":[
            {"id":"new-6","task_id":"task-3","posted_uid":"person-1","content":"Saved, and read too late","posted_at":"2026-03-04T10:00:00Z"}]}))],
        ),
        // Todoist does not show a comment that it has only just made. The repeat finds the same one.
        (slow(), vec![Usual, Status(404)]),
        (slow(), vec![Usual, found("new-13", "Not there yet")]),
        post(Some(34), "Not in the app yet", vec![Usual, Status(404)]),
        post(
            Some(34),
            "Not in the app yet",
            vec![Usual, found("new-14", "Not in the app yet")],
        ),
    ]
}

/// A change of each kind, which the worker then has to send to Todoist.
fn pushes() -> Vec<Ask> {
    let web = |method: Method, path, sent| ((Way::Web, method, path, None, sent), vec![]);
    let app = |method: Method, path, key, sent| ((Way::App, method, path, Some(key), sent), vec![]);
    let (post, patch, delete) = (|| Method::POST, || Method::PATCH, || Method::DELETE);
    vec![
        web(post(), "tasks", json!({"content":"For Todoist"})),
        web(patch(), "tasks/TASK102", json!({"priority":2})),
        web(
            patch(),
            "tasks/TASK102",
            json!({"priority":3,"expectedVersion":1}),
        ),
        web(
            post(),
            "tasks/reorder",
            json!({"taskIds":["TASK103","TASK101"]}),
        ),
        web(
            post(),
            "tasks/bulk",
            json!({"action":"priority","taskIds":["TASK102"],"priority":4}),
        ),
        web(
            post(),
            "tasks/bulk",
            json!({"action":"priority","taskIds":["TASK102"],"priority":4}),
        ),
        web(patch(), "tasks/projects/PROJECT102", json!({"color":"red"})),
        web(post(), "tasks/labels", json!({"name":"for-todoist"})),
        web(
            Method::PUT,
            "tasks/view-options",
            json!({"viewKey":"today","groupedBy":null,"sortedBy":"priority","sortOrder":"desc","showCompleted":false,"priority":null,"label":null}),
        ),
        app(
            post(),
            "tasks",
            21,
            json!({"id":"OWN98","title":"For Todoist, from the app"}),
        ),
        app(
            post(),
            "tasks",
            21,
            json!({"id":"OWN98","title":"For Todoist, from the app"}),
        ),
        app(post(), "tasks/OWN98/complete", 22, json!({"version":1})),
        app(
            post(),
            "tasks/reorder-day",
            23,
            json!({"taskIds":["TASK102","TASK101"]}),
        ),
        app(
            post(),
            "tasks/bulk",
            24,
            json!({"action":"priority","taskIds":["TASK102"],"priority":3}),
        ),
        app(
            patch(),
            "tasks/projects/PROJECT102",
            25,
            json!({"version":2,"color":"blue"}),
        ),
        // Its comments go with it.
        web(delete(), "tasks/TASK101", Value::Null),
    ]
}

/// An account on a small plan, which was never asked for its karma.
fn small() -> Vec<Ask> {
    let web = |method: Method, path, sent| ((Way::Web, method, path, None, sent), vec![]);
    let app = |method: Method, path, key, sent| ((Way::App, method, path, Some(key), sent), vec![]);
    let (post, patch) = (|| Method::POST, || Method::PATCH);
    let moved = json!({"action":"move","taskIds":["TASK153"],"projectId":"PROJECT152"});
    vec![
        web(
            post(),
            "tasks",
            json!({"content":"Three","projectId":"PROJECT152"}),
        ),
        web(
            post(),
            "tasks",
            json!({"content":"Labels","labels":["a","b"]}),
        ),
        web(patch(), "tasks/TASK153", json!({"projectId":"PROJECT152"})),
        web(post(), "tasks/TASK151/duplicate", Value::Null),
        web(post(), "tasks/bulk", moved.clone()),
        web(
            post(),
            "tasks/bulk",
            json!({"action":"labels","taskIds":["TASK153"],"addLabels":["a","b"]}),
        ),
        web(post(), "tasks/projects", json!({"name":"Third"})),
        web(
            post(),
            "tasks/sections",
            json!({"name":"Second","projectId":"PROJECT152"}),
        ),
        app(
            post(),
            "tasks",
            1,
            json!({"id":"OWN1","title":"Three","projectId":"PROJECT152"}),
        ),
        app(
            post(),
            "tasks",
            2,
            json!({"id":"OWN1","title":"Labels","labels":["a","b"]}),
        ),
        app(post(), "tasks/TASK151/duplicate", 3, json!({"id":"OWN1"})),
        app(post(), "tasks/bulk", 4, moved),
        app(
            post(),
            "tasks/projects",
            5,
            json!({"id":"OWN2","name":"Third"}),
        ),
        app(
            post(),
            "tasks/sections",
            6,
            json!({"id":"OWN3","name":"Second","projectId":"PROJECT152"}),
        ),
    ]
}

/// The webhook of Todoist, which only says that something changed.
async fn hooks(answers: &mut Answers<'_>, auth: &PgPool) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let key = hmac::Key::new(hmac::HMAC_SHA256, b"synthetic-hook");
    let event = json!({"event_name":"item:added","user_id":"person-2"});
    for (what, body, signed) in [
        ("a wrong signature", event.to_string(), false),
        ("a known person", event.to_string(), true),
        (
            "an unknown person",
            json!({"event_name":"item:added","user_id":404}).to_string(),
            true,
        ),
        // This one is known, but the connection ended.
        (
            "a former person",
            json!({"event_name":"item:added","user_id":"person-3"}).to_string(),
            true,
        ),
        ("no name", json!({"user_id":"person-2"}).to_string(), true),
        ("no JSON", "changed".into(), true),
    ] {
        let signature = hmac::sign(&key, if signed { body.as_bytes() } else { b"" });
        let request = answers
            .client
            .post(format!("{URL}/api/integrations/todoist/webhook"))
            .header("x-todoist-hmac-sha256", STANDARD.encode(signature))
            .body(body);
        answers
            .add(
                format!("Todoist POST /api/integrations/todoist/webhook with {what}"),
                request,
            )
            .await;
    }
    for person in ["todoist-other", "todoist-ended"] {
        let noted = noted(auth, person).await;
        note(
            answers,
            &format!("The worker gets for {person}"),
            json!(noted),
        );
    }
}

/// The weekly goal, which is kept in Todoist. Todoist is asked once in a minute, so each
/// answer needs a server that did not ask yet.
fn weeks() -> Vec<Vec<Ask>> {
    use Next::{Refused, Status, Usual};
    let goals = "weekly-goals";
    let patch = |sent, next| ((Way::Web, Method::PATCH, goals, None, sent), next);
    let read = |next| (get(Way::Web, goals).0, next);
    vec![
        vec![read(vec![Status(401)])],
        vec![read(vec![Status(500)])],
        vec![
            patch(json!({"goal":"tasks","target":25}), vec![Refused(400)]),
            patch(json!({"goal":"tasks","target":25}), vec![Status(401)]),
            patch(json!({"goal":"tasks","target":25}), vec![Status(500)]),
            patch(json!({"goal":"tasks","target":0}), vec![]),
            patch(json!({"goal":"tasks","target":25,"on":true}), vec![]),
            patch(
                json!({"goal":"tasks","target":25}),
                vec![Usual, Status(500)],
            ),
            patch(json!({"goal":"tasks","target":25}), vec![]),
            patch(json!({"goal":"tasks","on":false}), vec![]),
            patch(json!({"paused":true,"week":"MONDAY"}), vec![]),
            // A new target turns the goal on again.
            patch(json!({"goal":"tasks","target":25}), vec![]),
            patch(json!({"goal":"tasks","on":false}), vec![]),
        ],
    ]
}

/// Until the server no longer looks for earlier weeks, and what it asked for them.
async fn earlier(answers: &mut Answers<'_>, todoist: &Todoist, person: &Person<'_>) {
    while body(person.get(Way::Web, "weekly-goals"), 200).await["goals"]["tasks"]["filling"] == true
    {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let asked = std::mem::take(&mut todoist.earlier.lock().unwrap().0);
    note_weeks(answers, "Todoist was asked for earlier weeks", json!(asked));
    ask(
        answers,
        todoist,
        &[person],
        vec![get(Way::Web, "weekly-goals")],
    )
    .await;
}

/// Where the sync of the app is, after everything until now.
async fn synced(person: &Person<'_>) -> String {
    let page = body(person.get(Way::App, "tasks/sync?limit=500"), 200).await;
    assert_eq!(page["hasMore"], false);
    page["cursor"].as_str().unwrap().to_owned()
}

async fn newest(person: &Person<'_>, day: &Day) -> DateTime<Utc> {
    let path = day.fill(0, "tasks/TASK101");
    let task = body(person.get(Way::App, &path), 200).await;
    task["task"]["createdAt"].as_str().unwrap().parse().unwrap()
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let (mut setup, mut todoist) = start(false).await;
    let (client, auth) = (setup.client.clone(), setup.auth.clone());
    let linked = Person::sign_in(&client, &auth, "todoist-linked", 1).await;
    let other = Person::sign_in(&client, &auth, "todoist-other", 2).await;
    let ended = Person::sign_in(&client, &auth, "todoist-ended", 3).await;
    let goals = Person::sign_in(&client, &auth, "todoist-goals", 4).await;
    let quiet = Person::sign_in(&client, &auth, "todoist-small", 5).await;
    let day = Day::of(&linked).await;
    let newest = newest(&linked, &day).await;
    let mut answers = Answers::new(&client, &[], newest, FIXTURE, prepare);
    let on = |todoist: &Todoist| *todoist.day.lock().unwrap() = Some(day.clone());

    on(&todoist);
    ask(&mut answers, &todoist, &[&linked, &other, &ended], reads()).await;
    ask(&mut answers, &todoist, &[&linked], failures()).await;
    left(&mut answers, &auth, &linked).await;

    drop(setup);
    (setup, todoist) = start(false).await;
    on(&todoist);
    ask(&mut answers, &todoist, &[&linked], changes()).await;
    // This server has no credentials of its own for Todoist, so it does not offer a sync.
    let path = "integrations/todoist/sync";
    let sync = (Way::Web, Method::POST, path, None, Value::Null);
    let sync = vec![(sync, vec![])];
    ask(&mut answers, &todoist, &[&linked], sync).await;
    for person in [&linked, &other, &ended] {
        left(&mut answers, &auth, person).await;
    }
    let cursor = synced(&linked).await;
    ask(&mut answers, &todoist, &[&linked], pushes()).await;
    let path = format!("tasks/sync?cursor={cursor}");
    let name = "todoist-linked GET /api/v1/tasks/sync (since those changes)".into();
    answers.add(name, linked.get(Way::App, &path)).await;
    ask(&mut answers, &todoist, &[&quiet], small()).await;
    hooks(&mut answers, &auth).await;

    for (number, asks) in weeks().into_iter().enumerate() {
        drop(setup);
        (setup, todoist) = start(false).await;
        on(&todoist);
        // The first time the earlier weeks cannot be read.
        todoist.earlier.lock().unwrap().1 = if number == 0 { 500 } else { 200 };
        ask(&mut answers, &todoist, &[&goals], asks).await;
        earlier(&mut answers, &todoist, &goals).await;
    }
    // The first five are those from before.
    let known = (1..6).map(|n| (format!("new-{n}"), String::new()));
    todoist.notes.lock().unwrap().extend(known);
    ask(&mut answers, &todoist, &[&linked], unread()).await;
    drop(setup);
    (setup, _) = start(true).await;
    note(&mut answers, "The server", json!("changes nothing"));
    hooks(&mut answers, &auth).await;
    drop(setup);
    answers.compare("todoist", include_str!("todoist_answers.json"));
}
