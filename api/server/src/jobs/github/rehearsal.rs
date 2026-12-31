//! Local provider and queue. Only exercised by the disposable PostgreSQL test.
use super::*;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use chrono::Utc;
use std::env;

async fn graph(h: HeaderMap, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    if h["authorization"] == "Bearer synthetic-only" {
        return (StatusCode::UNAUTHORIZED, Json(json!({})));
    }
    assert_eq!(h["authorization"], "Bearer renewed");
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
    (StatusCode::OK, Json(json!({"data":data})))
}

#[tokio::test]
#[ignore = "only with isolated local database and Redis"]
async fn github_round_trip() {
    let port = |key| env::var(key).unwrap().parse::<u16>().unwrap();
    let pass = |key| env::var(key).unwrap().parse::<Uuid>().unwrap();
    let db = PgPool::connect(&format!(
        "postgres://km_test_worker:{}@127.0.0.1:{}/km_github",
        pass("PROBE_PG_PASSWORD"),
        port("PROBE_PG_PORT")
    ))
    .await
    .unwrap();
    let url = format!(
        "redis://:{}@127.0.0.1:{}",
        pass("PROBE_PASSWORD"),
        port("PROBE_PORT")
    );
    let q = schedules::connect("github-rehearsal", &RedisConnectionOptions::new().url(&url))
        .await
        .unwrap();
    async fn installations() -> Json<Value> {
        Json(json!({"installations":(6..=50).map(|id|json!({"id":id})).collect::<Vec<_>>()}))
    }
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
    let routes = Router::new()
        .route("/graphql", post(graph))
        .route("/access_token", post(renew))
        .route("/user/installations", get(installations))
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
    let first = sync::execute(&db, &q, None, &app).await.unwrap().unwrap();
    assert_eq!(first["complete"], false);
    assert!(first["retryAt"].is_string());
    // Keep the first delayed job available to the TypeScript interop check.
    let next = schedules::connect("github-long", &RedisConnectionOptions::new().url(&url))
        .await
        .unwrap();
    let partial = sync::execute(&db, &next, Some("gh"), &app)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(partial["complete"], false);
    assert_eq!(partial["requests"], 40);
    let last = sync::execute(&db, &next, Some("gh"), &app)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(last["complete"], true);
    server.abort();
    q.close().await;
    next.close().await;
}
