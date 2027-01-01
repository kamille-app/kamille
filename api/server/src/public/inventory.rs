//! `api/routes.json` lists every mounted method and path, with the status that
//! a signed-out caller gets while the database is unavailable. This tests
//! dispatch only. Provider behavior still needs its own fixtures.
use super::*;
use kamille_api::identity::CookieName;
use std::collections::{BTreeMap, BTreeSet};
use tower::ServiceExt;

const VERBS: [&str; 9] = [
    "get", "head", "delete", "options", "patch", "post", "put", "trace", "connect",
];

/// Every `METHOD /path` of a router, read from the router itself. Axum shows
/// its routes only through `Debug`. That text is not a stable interface, so
/// anything unexpected in it panics, and `reads_the_routes_of_a_router` checks
/// each kind of registration. `ANY` answers every method not listed as well.
pub(super) fn mounted(app: &Router) -> BTreeSet<String> {
    fn by_id(text: &str) -> BTreeMap<&str, &str> {
        text.split("RouteId(")
            .skip(1)
            .map(|entry| entry.split_once("): ").unwrap())
            .collect()
    }
    let text = format!("{app:?}");
    let (_, text) = text.split_once("PathRouter { routes: {").unwrap();
    let (text, _) = text.split_once(", fallback_router: ").unwrap();
    let (routes, paths) = text.split_once("node: Node { paths: {").unwrap();
    let (routes, paths) = (by_id(routes), by_id(paths));
    assert!(!routes.is_empty() && routes.keys().eq(paths.keys()));
    let mut found = BTreeSet::new();
    for (id, route) in routes {
        let path = paths[id].split('"').nth(1).unwrap();
        // A whole service in place of handlers does not tell its methods.
        if route.starts_with("Route(") {
            found.insert(format!("ANY {path}"));
            continue;
        }
        let field = |name: &str| route.split_once(&format!(" {name}: ")).unwrap().1;
        for verb in VERBS {
            if !field(verb).starts_with("None") {
                found.insert(format!("{} {path}", verb.to_uppercase()));
            }
        }
        if !field("fallback").starts_with("Default(") {
            found.insert(format!("ANY {path}"));
        }
    }
    found
}

/// The assembled router, with a database that never answers.
pub(super) async fn offline() -> Router {
    let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
    pool.close().await;
    let secret = b"synthetic-unavailable-test-session-key";
    let identity = Identity::new(pool.clone(), secret, CookieName::Secure).unwrap();
    router(pool, None, Arc::new(identity)).unwrap()
}

/// A path that the template matches.
pub(super) fn sample(template: &str) -> String {
    let segment = |s| {
        if str::starts_with(s, '{') {
            "example"
        } else {
            s
        }
    };
    template
        .split('/')
        .map(segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// Ask as a new visitor each time, so that no answer is a rate limit.
pub(super) async fn ask(app: &Router, method: &str, path: &str, origin: Option<&str>) -> Response {
    static PEERS: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(1);
    let [a, b] = PEERS
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .to_be_bytes();
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .extension(ConnectInfo(SocketAddr::from(([127, 0, a, b], 3000))));
    if let Some(origin) = origin {
        req = req.header("origin", origin);
    }
    let req = req.body(Body::empty()).unwrap();
    app.clone().oneshot(req).await.unwrap()
}

async fn record_path(path: MatchedPath, req: Request, next: Next) -> Response {
    let mut response = next.run(req).await;
    response.extensions_mut().insert(path);
    response
}

fn is_v1(path: &str) -> bool {
    path == "/api/v1" || path.starts_with("/api/v1/")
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

#[test]
fn reads_the_routes_of_a_router() {
    use axum::routing::{any, delete, get_service, post};
    let ok = || async { StatusCode::OK };
    let nested = Router::new().route("/{id}", delete(ok)).layer(Extension(1));
    let app = Router::new()
        .route("/both", get(ok))
        .route("/both", post(ok))
        .route("/any", any(ok))
        .route("/some", get(ok).fallback(ok))
        .route("/service", get_service(any(ok)))
        .route_service("/whole", any(ok))
        .merge(Router::new().route("/files/{*path}", patch(ok).options(ok)))
        .nest("/nested", nested)
        .fallback(ok)
        .layer(Extension(2));
    let expected = [
        "ANY /any",
        "ANY /some",
        "ANY /whole",
        "DELETE /nested/{id}",
        "GET /both",
        "GET /service",
        "GET /some",
        "OPTIONS /files/{*path}",
        "PATCH /files/{*path}",
        "POST /both",
    ];
    assert_eq!(mounted(&app), expected.map(String::from).into());
}

/// The first part of a path, which one feature has for itself: `tasks` for `/api/v1/tasks/today`.
fn area(path: &str) -> &str {
    let mut parts = path.split('/');
    parts
        .find(|part| !["", "api", "v1"].contains(part))
        .unwrap_or_default()
}

/// Two people who each add a route of their own feature then change different places.
#[test]
fn an_empty_line_separates_the_areas_of_the_list() {
    let text = include_str!("../../../routes.json");
    for group in text.split("\n  }") {
        let mut areas = BTreeSet::new();
        for block in group.split("\n\n") {
            let routes = block.lines().filter_map(|line| line.split('"').nth(1));
            let paths = routes.filter_map(|route| route.split_once(' '));
            let found: BTreeSet<_> = paths.map(|(_, path)| area(path)).collect();
            assert!(found.len() < 2, "No empty line between {found:?}");
            for area in found {
                assert!(areas.insert(area), "The routes of {area} are in two places");
            }
        }
    }
}

#[tokio::test]
async fn every_mounted_route_is_listed_with_its_signed_out_status() {
    let listed: BTreeMap<String, BTreeMap<String, u16>> =
        serde_json::from_str(include_str!("../../../routes.json")).unwrap();
    let count = listed.values().map(BTreeMap::len).sum::<usize>();
    let listed: BTreeMap<_, _> = listed.into_values().flatten().collect();
    assert_eq!(listed.len(), count, "A route is listed in two groups");
    let app = offline().await;
    let mounted = mounted(&app);
    let missing: Vec<_> = listed.keys().filter(|r| !mounted.contains(*r)).collect();
    let unlisted: Vec<_> = mounted
        .iter()
        .filter(|r| !listed.contains_key(*r))
        .collect();
    assert!(
        missing.is_empty() && unlisted.is_empty(),
        "In api/routes.json but not mounted: {missing:?}. Mounted but not in api/routes.json: {unlisted:?}"
    );

    let app = app.route_layer(middleware::from_fn(record_path));
    let mut wrong = vec![];
    for (route, status) in &listed {
        let (method, path) = route.split_once(' ').unwrap();
        let method = if method == "ANY" { "GET" } else { method };
        let origin = (!is_v1(path)).then_some("https://kamille.app");
        let response = ask(&app, method, &sample(path), origin).await;
        let matched = response.extensions().get::<MatchedPath>();
        assert_eq!(matched.map(MatchedPath::as_str), Some(path), "{route}");
        let found = response.status();
        if found != *status || is_v1(path) && !bearer_challenge(response).await {
            wrong.push(format!("\"{route}\": {}", found.as_u16()));
        }
    }
    assert!(wrong.is_empty(), "Unexpected answers: {wrong:#?}");

    // The token comes before a wrong method and before an unknown address.
    for (method, path) in [
        ("DELETE", "/api/v1/about"),
        ("GET", "/api/v1/nonexistent"),
        ("POST", "/api/v1/nonexistent/nested"),
        ("OPTIONS", "/api/v1/nonexistent"),
    ] {
        let response = ask(&app, method, path, None).await;
        assert!(bearer_challenge(response).await, "{method} {path}");
    }
}
