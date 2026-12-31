//! Exceed each limit that has its own rule for a path. The answer must come
//! from that limit and not from the general one for changes. No request here
//! is valid, so none changes anything or reaches a provider.
use crate::*;
use reqwest::Method;

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let ask = |method: Method, path: &str| {
        let request = client.request(method, format!("{URL}{path}"));
        let request = if path.starts_with("/api/v1/") {
            request.bearer_auth(token)
        } else {
            request.header("cookie", cookie).header("origin", ORIGIN)
        };
        async move {
            let response = request.json(&json!({})).send().await.unwrap();
            let wait = response
                .headers()
                .get(header::RETRY_AFTER)
                .map(|v| v.to_str().unwrap().parse::<u64>().unwrap());
            assert_eq!(response.status() == 429, wait.is_some());
            wait
        }
    };
    let change = || ask(Method::POST, "/api/fitness/preferences");

    // A minute, for 60 requests.
    let batches = "/api/v1/apple-health/batches";
    for _ in 0..60 {
        assert_eq!(ask(Method::POST, batches).await, None);
    }
    assert!(ask(Method::POST, batches).await.is_some());
    assert_eq!(change().await, None);

    // Ten minutes, for 10 requests from the website and the app together.
    let web = "/api/integrations/hevy/connect";
    let app = "/api/v1/fitness/connections/hevy";
    for _ in 0..5 {
        assert_eq!(ask(Method::POST, web).await, None);
        assert_eq!(ask(Method::PUT, app).await, None);
    }
    for (method, path) in [(Method::POST, web), (Method::PUT, app)] {
        let wait = ask(method, path).await;
        assert!(wait.is_some_and(|s| s > 60), "{path}");
    }

    // Fifteen minutes, for 5 requests.
    let erase = "/api/account/delete";
    for _ in 0..5 {
        assert_eq!(ask(Method::POST, erase).await, None);
    }
    let wait = ask(Method::POST, erase).await;
    assert!(wait.is_some_and(|s| s > 600), "{erase}");
    assert_eq!(change().await, None);

    // A minute, for 30 requests. Other reads go on.
    let places = "/api/weather/places";
    for _ in 0..30 {
        assert_eq!(ask(Method::GET, places).await, None);
    }
    assert!(ask(Method::GET, places).await.is_some());
    assert_eq!(ask(Method::GET, "/api/fitness/preferences").await, None);

    // An hour, for 120 requests. The limit for changes ends the last of them
    // too, but only for a minute.
    let complete = "/api/uploads/complete";
    for _ in 0..120 {
        assert!(ask(Method::POST, complete).await.is_none_or(|s| s <= 60));
    }
    let wait = ask(Method::POST, complete).await;
    assert!(wait.is_some_and(|s| s > 60), "{complete}");

    // A minute, for 120 requests from one network, without an account.
    let hook = || client.post(format!("{URL}/api/integrations/strava/webhook/callback"));
    let mut limited = None;
    for n in 0..=120 {
        let response = hook().json(&json!({})).send().await.unwrap();
        if response.status() == 429 {
            limited = Some(n);
            break;
        }
        assert_eq!(response.status(), 400);
    }
    assert!(limited.is_some());
    sign_in_routes(client).await;
}

/// The rule for these looks at the middle and the end of a path. A code route
/// that it does not know would only have the wide limit of the others.
async fn sign_in_routes(client: &Client) {
    let listed: Value = serde_json::from_str(include_str!("../../../routes.json")).unwrap();
    let mut groups = [vec![], vec![], vec![]];
    for route in listed.as_object().unwrap().values().flat_map(|v| {
        v.as_object()
            .unwrap()
            .keys()
            .filter_map(|r| r.strip_prefix("POST /api/auth/"))
    }) {
        let mut answered = 0;
        while answered < 6 {
            let request = client
                .post(format!("{URL}/api/auth/{route}"))
                .header("origin", ORIGIN)
                .json(&json!({}));
            if request.send().await.unwrap().status() == 429 {
                break;
            }
            answered += 1;
        }
        // Others in this test may have signed in just now.
        groups[match answered {
            ..=3 => 0,
            5 => 1,
            _ => 2,
        }]
        .push(route);
    }
    assert_eq!(
        groups,
        [
            vec![
                "request-password-reset",
                "reset-password",
                "send-verification-email",
                "sign-in/email",
            ],
            vec![
                "change-email/code/confirm",
                "change-email/code/send",
                "change-password",
                "sign-up/code/finish",
                "sign-up/code/send",
                "sign-up/code/verify",
            ],
            vec![
                "change-email",
                "revoke-other-sessions",
                "sign-out",
                "sign-up/email",
            ],
        ]
    );
}
