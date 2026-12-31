//! Count method/path registrations, independent of the private Rust router.
//! This tests dispatch only. Provider behavior still needs its own fixtures.
use super::*;
use kamille_api::identity::CookieName;
use tower::ServiceExt;

fn is_v1(path: &str) -> bool {
    path == "/api/v1" || path.starts_with("/api/v1/")
}

async fn record_path(path: MatchedPath, req: Request, next: Next) -> Response {
    let mut response = next.run(req).await;
    response.extensions_mut().insert(path);
    response
}

fn mounted(response: &Response, path: &str) -> bool {
    // Axum sets Allow on a method fallback even if authentication turned
    // its 405 into a 401. A matched path alone cannot prove the verb exists.
    if response.status() == StatusCode::METHOD_NOT_ALLOWED
        || response.headers().contains_key(header::ALLOW)
    {
        return false;
    }
    let Some(template) = response.extensions().get::<MatchedPath>() else {
        return false;
    };
    // Compare segment kinds as well as literals. A parameter must not
    // claim a missing static route, nor a catch-all a missing parameter.
    template
        .as_str()
        .split('/')
        .map(|s| {
            if s.starts_with('{') && !s.starts_with("{*") && s.ends_with('}') {
                ":"
            } else {
                s
            }
        })
        .eq(path
            .split('/')
            .map(|s| if s.starts_with(':') { ":" } else { s }))
}

async fn bearer_challenge(response: Response) -> bool {
    if response.status() != StatusCode::UNAUTHORIZED
        || !response
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .is_some_and(|v| v == "Bearer")
    {
        return false;
    }
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    serde_json::from_slice::<serde_json::Value>(&body)
        .is_ok_and(|value| value["error"]["code"] == "unauthorized")
}

#[tokio::test]
async fn direct_dispatch() {
    let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
    pool.close().await;
    let identity = Identity::new(
        pool.clone(),
        b"synthetic-unavailable-test-session-key",
        CookieName::Secure,
    )
    .unwrap();
    let router = router(pool, None, Arc::new(identity))
        .unwrap()
        .route_layer(middleware::from_fn(record_path));
    // Isolate signed-out rate limits without disabling the real middleware.
    let mut peers = 1u16..;
    let mut dispatch = |method: Method, path: &str| {
        let [a, b] = peers.next().unwrap().to_be_bytes();
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .extension(ConnectInfo(SocketAddr::from(([127, 0, a, b], 3000))));
        if !is_v1(path) {
            req = req.header("origin", "https://kamille.app");
        }
        let req = req.body(Body::empty()).unwrap();
        let app = router.clone();
        async move { app.oneshot(req).await.unwrap() }
    };
    assert!(mounted(
        &dispatch(Method::GET, "/api/tasks").await,
        "/api/tasks"
    ));
    assert!(!mounted(
        &dispatch(Method::DELETE, "/api/streak").await,
        "/api/streak"
    ));
    assert!(!mounted(
        &dispatch(Method::GET, "/api/nonexistent").await,
        "/api/nonexistent"
    ));

    let inventory: std::collections::BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../../../routes.json")).unwrap();
    assert!(inventory["web"].len() >= 304);
    assert!(inventory["v1"].len() >= 264);
    let input = inventory
        .values()
        .flatten()
        .map(String::as_str)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(input.len(), inventory.values().map(Vec::len).sum::<usize>());
    let mut registered = vec![];
    let mut auth_errors = vec![];
    for &key in &input {
        let (method, path) = key.split_once(' ').unwrap();
        let sample = path
            .split('/')
            .map(|s| if s.starts_with(':') { "example" } else { s })
            .collect::<Vec<_>>()
            .join("/");
        let response = dispatch(method.parse().unwrap(), &sample).await;
        if mounted(&response, path) {
            registered.push(key);
            if is_v1(path) && !bearer_challenge(response).await {
                auth_errors.push(key);
            }
        }
    }
    // A real method miss must not earn coverage even when auth runs first.
    let wrong_method = dispatch(Method::DELETE, "/api/v1/about").await;
    assert!(!mounted(&wrong_method, "/api/v1/about"));
    if !bearer_challenge(wrong_method).await {
        auth_errors.push("DELETE /api/v1/about");
    }
    // ANY /api/v1/$ is a token-protected fallback, never an explicit endpoint.
    for key in [
        "GET /api/v1",
        "GET /api/v1/",
        "GET /api/v1/nonexistent",
        "POST /api/v1/nonexistent/nested",
        "OPTIONS /api/v1/nonexistent",
    ] {
        let (method, path) = key.split_once(' ').unwrap();
        if !bearer_challenge(dispatch(method.parse().unwrap(), path).await).await {
            auth_errors.push(key);
        }
    }
    let missing: Vec<_> = input
        .into_iter()
        .filter(|key| !registered.contains(key))
        .collect();
    assert!(missing.is_empty(), "Missing routes: {missing:?}");
    assert!(
        auth_errors.is_empty(),
        "Missing challenges: {auth_errors:?}"
    );
}

#[tokio::test]
async fn signed_out_fallbacks_cannot_claim_an_explicit_route() {
    let denied = || async { StatusCode::UNAUTHORIZED };
    let app = Router::new()
        .route("/api/v1/books/{id}", get(denied).fallback(denied))
        .route("/api/v1/{*rest}", axum::routing::any(denied))
        .route_layer(middleware::from_fn(record_path));
    for (method, sample, expected, registered) in [
        (
            "GET",
            "/api/v1/books/example",
            "/api/v1/books/:bookId",
            true,
        ),
        (
            "POST",
            "/api/v1/books/example",
            "/api/v1/books/:bookId",
            false,
        ),
        ("GET", "/api/v1/books/recent", "/api/v1/books/recent", false),
        ("GET", "/api/v1/example", "/api/v1/:id", false),
    ] {
        let req = Request::builder()
            .method(method)
            .uri(sample)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            mounted(&response, expected),
            registered,
            "{method} {expected}"
        );
    }
}
