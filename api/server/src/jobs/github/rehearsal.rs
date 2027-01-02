//! Local provider and queue. Only exercised by the disposable PostgreSQL test.
use super::*;
use crate::jobs::{productivity_queue, schedules};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use bullmq::options::RedisConnectionOptions;
use chrono::Utc;
use std::{
    env,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

async fn graph(h: HeaderMap, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    if h["authorization"] == "Bearer synthetic-only" {
        return (StatusCode::UNAUTHORIZED, Json(json!({})));
    }
    assert_eq!(h["authorization"], "Bearer renewed");
    (StatusCode::OK, Json(answer(&body)))
}
/// What GitHub says to each question.
pub(super) fn answer(body: &Value) -> Value {
    let name = body["query"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .split('(')
        .next()
        .unwrap();
    let done = json!({"nodes":[],"pageInfo":{"hasNextPage":false}});
    let now = Utc::now();
    // One day for every pass, also when the day changes between them.
    let quarter = super::pages::start(&super::pages::quarter(now)).unwrap();
    let data = match name {
        "KamilleViewer" => {
            json!({"viewer":{"id":"node","createdAt":quarter}})
        }
        "KamilleContributions" => json!({"viewer":{"contributionsCollection":{
            "commitContributionsByRepository":[{"repository":{"id":"public","nameWithOwner":"user/public","isPrivate":false},
            "contributions":{"nodes":[{"occurredAt":quarter,"commitCount":2}]}}],
            "pullRequestReviewContributions":done}}}),
        "KamillePullRequests" => json!({"viewer":{"pullRequests":done}}),
        "KamilleIssues" => json!({"viewer":{"issues":done}}),
        "KamilleComments" => json!({"viewer":{"issueComments":done}}),
        "KamilleRepoHistory" => {
            let after = &body["variables"]["after"];
            let first = after.is_null();
            if !first {
                assert_eq!(after, "next");
            }
            let mut answer = json!({"repository":{"id":"private","isPrivate":true,"nameWithOwner":"user/private",
              "defaultBranchRef":{"target":{"history":{"nodes":[{"authoredDate":body["variables"]["since"].as_str().unwrap().parse::<chrono::DateTime<Utc>>().unwrap()+chrono::TimeDelta::days(14)}],
              "pageInfo":{"hasNextPage":first,"endCursor":"next"}}}}}});
            if first {
                answer["rateLimit"] =
                    json!({"remaining":100,"resetAt":now+chrono::TimeDelta::minutes(10)});
            }
            answer
        }
        _ => panic!("unexpected query"),
    };
    json!({"data":data})
}

fn port(key: &str) -> u16 {
    env::var(key).unwrap().parse().unwrap()
}
fn pass(key: &str) -> Uuid {
    env::var(key).unwrap().parse().unwrap()
}
async fn database() -> PgPool {
    PgPool::connect(&format!(
        "postgres://km_test_worker:{}@127.0.0.1:{}/km_github",
        pass("PROBE_PG_PASSWORD"),
        port("PROBE_PG_PORT")
    ))
    .await
    .unwrap()
}
async fn queue(name: &'static str) -> bullmq::Queue {
    let url = format!(
        "redis://:{}@127.0.0.1:{}",
        pass("PROBE_PASSWORD"),
        port("PROBE_PORT")
    );
    schedules::connect(name, &RedisConnectionOptions::new().url(&url))
        .await
        .unwrap()
}
/// The rest of the provider. Only the first installation has a repository.
async fn serve(graph: Router, last: u32) -> (App, tokio::task::JoinHandle<()>) {
    async fn repositories(axum::extract::Path(id): axum::extract::Path<u32>) -> Json<Value> {
        if id != 6 {
            return Json(json!({"repositories":[]}));
        }
        Json(
            json!({"repositories":[{"node_id":"private","full_name":"user/private","default_branch":"main","private":true}]}),
        )
    }
    async fn renew() -> Json<Value> {
        Json(json!({"access_token":"renewed","refresh_token":"next","expires_in":3600}))
    }
    let installations =
        json!({"installations":(6..=last).map(|id|json!({"id":id})).collect::<Vec<_>>()});
    let routes = graph
        .route("/access_token", post(renew))
        .route(
            "/user/installations",
            get(async move || Json(installations)),
        )
        .route("/user/installations/{id}/repositories", get(repositories));
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = url::Url::parse(&format!("http://{}/", socket.local_addr().unwrap())).unwrap();
    let server = tokio::spawn(async move { axum::serve(socket, routes).await.unwrap() });
    let app = App {
        id: "test".into(),
        secret: "fixture".into(),
        key: Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap(),
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        token: api.join("access_token").unwrap(),
        api,
    };
    (app, server)
}

/// One sync, and the next one in the queue, as the server does it.
async fn execute(db: &PgPool, q: &bullmq::Queue, user: Option<&str>, app: &App) -> Option<Value> {
    let (stats, next) = sync::once(db, user, app, sync::RUN).await.unwrap()?;
    productivity_queue::github_next(q, next).await.unwrap();
    Some(stats)
}

#[tokio::test]
#[ignore = "only with isolated local database and Redis"]
async fn github_round_trip() {
    let db = database().await;
    let q = queue("github-rehearsal").await;
    let (app, server) = serve(Router::new().route("/graphql", post(graph)), 50).await;
    let first = execute(&db, &q, None, &app).await.unwrap();
    assert_eq!(first["complete"], false);
    assert!(first["retryAt"].is_string());
    // Keep the first delayed job available to the TypeScript interop check.
    let next = queue("github-long").await;
    let partial = execute(&db, &next, Some("gh"), &app).await.unwrap();
    assert_eq!(partial["complete"], false);
    assert_eq!(partial["requests"], 40);
    let last = execute(&db, &next, Some("gh"), &app).await.unwrap();
    assert_eq!(last["complete"], true);
    server.abort();
    q.close().await;
    next.close().await;
}

/// Commits by day. The fourth day is on both pages.
const PAGES: [[i64; 4]; 2] = [[5, 5, 5, 4], [4, 3, 2, 1]];

struct History {
    db: PgPool,
    from: pages::Time,
    /// Whether the rate limit ends a run after the first page.
    stops: AtomicBool,
    /// The total at each request for the second page.
    between: Mutex<Vec<i64>>,
}
impl History {
    /// What the pages of Kamille add up.
    async fn commits(&self) -> i64 {
        sqlx::query_scalar(
            "SELECT coalesce(sum(count),0)::bigint FROM public.kamille_api_github_counts WHERE user_id='gh-history' AND kind='commit'",
        )
        .fetch_one(&self.db)
        .await
        .unwrap()
    }
    /// The runs that the sync history shows unless somebody asks for all.
    async fn shown(&self) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM public.kamille_api_sync_history WHERE user_id='gh-history' AND is_candidate",
        )
        .fetch_one(&self.db)
        .await
        .unwrap()
    }
}

async fn paged(
    State(history): State<Arc<History>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let (status, Json(mut answer)) = graph(headers, Json(body.clone())).await;
    if answer["data"]["viewer"]["createdAt"].is_string() {
        answer["data"]["viewer"]["createdAt"] = json!(history.from);
    }
    if answer["data"]["repository"].is_object() {
        let second = !body["variables"]["after"].is_null();
        if second {
            let total = history.commits().await;
            history.between.lock().unwrap().push(total);
        }
        answer["data"]["repository"]["defaultBranchRef"]["target"]["history"]["nodes"] = PAGES
            [usize::from(second)]
        .iter()
        .map(|day| json!({"authoredDate":history.from+chrono::TimeDelta::days(*day)}))
        .collect();
        if !history.stops.load(Ordering::Relaxed) {
            answer["data"]["rateLimit"] = Value::Null;
        }
    }
    (status, Json(answer))
}

#[tokio::test]
#[ignore = "only with isolated local database and Redis"]
async fn github_round_trip_of_two_pages() {
    let db = database().await;
    let q = queue("github-history").await;
    // The worker looks back 14 days and starts at that quarter. One day less
    // here, so that midnight during the test does not move the start.
    let from = Utc::now() - chrono::TimeDelta::days(13);
    let history = Arc::new(History {
        db: db.clone(),
        from: pages::start(&pages::quarter(from)).unwrap(),
        stops: AtomicBool::new(false),
        between: Mutex::default(),
    });
    let routes = Router::new()
        .route("/graphql", post(paged))
        .with_state(history.clone());
    let (app, server) = serve(routes, 6).await;
    let poll = async || {
        let out = execute(&db, &q, Some("gh-history"), &app).await.unwrap();
        let count = |key: &str| out[key].as_u64().unwrap();
        (out["complete"] == true, count("inserted"), count("updated"))
    };
    let between = || std::mem::take(&mut *history.between.lock().unwrap());

    assert!(poll().await.0);
    let whole = history.commits().await;
    assert!(whole > 8, "{whole}");
    assert_eq!(between(), [whole - 8], "a part of the history was saved");
    assert_eq!(history.shown().await, 1);
    for _ in 0..2 {
        assert_eq!(poll().await, (true, 0, 0), "nothing changed");
        assert_eq!(between(), [whole], "a part of the history was missing");
    }
    assert_eq!(history.commits().await, whole);
    assert_eq!(history.shown().await, 1, "a run without changes is shown");

    // Not right yet: a run that ends between two pages leaves the total too
    // low, and the next one counts the three days on the second page as new.
    history.stops.store(true, Ordering::Relaxed);
    assert_eq!(poll().await, (false, 0, 1));
    assert_eq!(history.commits().await, whole - 4);
    assert_eq!(poll().await, (true, 3, 1));
    assert_eq!(between(), [whole - 4]);
    assert_eq!(history.commits().await, whole);
    assert_eq!(history.shown().await, 3);
    server.abort();
    q.close().await;
}
