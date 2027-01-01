//! Asks every GET behind the sign-in while the database has no free connection. Each
//! has to say that it can be sent again. `tests/direct/reads.txt` has an address for
//! every route.
use super::*;
use kamille_api::identity::CookieName;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

/// What answers something else, and why: the start of the address, or all of it up to
/// the `?` after a `=`. An entry that says it after all fails the test too.
const OTHERS: &[(&str, &[&str])] = &[
    (
        "These do not say it yet: connections, integrations and the calendar",
        &[
            "/api/calendar/",
            "/api/integrations/accounts",
            "/api/integrations/apple-health",
            "/api/integrations/github/sharing",
            "/api/integrations/google-calendar/calendars",
            "/api/integrations/providers",
            "/api/integrations/strava/stored",
            "/api/integrations/sync-history",
            "/api/v1/apple-health",
            "/api/v1/connections",
            "/api/v1/fitness/connections",
        ],
    ),
    (
        "These do not say it yet: the access of assistants",
        &[
            "/api/muse/token",
            "/api/v1/ai-apps",
            "/api/v1/connector-tokens",
        ],
    ),
    (
        "They need no database with this address or these settings",
        &[
            "/api/integrations/github/activity",
            "/api/integrations/github/available",
            "/api/integrations/spotify/playlist-search",
            "/api/notifications/fixture",
            "/api/nutrition/food-pictures/search",
            "/api/nutrition/foods/search?q=o",
            "/api/reading/catalog",
            "/api/v1/about",
            "/api/v1/github/activity",
            "/api/v1/nutrition/foods?q=o",
            "/api/v1/settings/weather/places",
            "/api/weather/places",
        ],
    ),
    (
        "They go somewhere else, and must not be repeated by themselves",
        &[
            "/api/integrations/github/callback",
            "/api/integrations/github/connect",
            "/api/integrations/github/setup",
            "/api/integrations/google-calendar/c",
            "/api/integrations/hardcover/",
            "/api/integrations/spotify/c",
            "/api/integrations/strava/c",
            "/api/integrations/strava/webhook/",
            "/api/integrations/todoist/",
            "/api/integrations/whoop/",
        ],
    ),
    (
        "They are not in these two routers. The tests in tests/direct/busy*.rs ask them",
        &[
            "/api/dashboard/bootstrap",
            "/api/files/",
            "/api/profile/address",
            "/api/social/profile/",
        ],
    ),
    (
        "It is not in these two routers, and does not say it yet",
        &["/api/oauth/consent"],
    ),
    (
        "They need the jobs or a real sign-in. The tests in tests/direct/busy*.rs ask them",
        &[
            "/api/account/delete",
            "/api/v1/feed",
            "/api/v1/nutrition/entries/",
            "/api/v1/nutrition/photo-uploads",
            "=/api/v1/posts/workout:c5040000-0000-4000-8000-000000000002",
            "/api/v1/profiles/reads_friend/posts",
            "/api/v1/settings/account-deletion",
            "/api/v1/watching/search",
        ],
    ),
];

#[tokio::test]
async fn every_read_can_be_sent_again() {
    // Nothing listens there, so the wait for a connection ends without one.
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(20))
        .connect_lazy("postgres://127.0.0.1:1/busy")
        .unwrap();
    let secret = b"synthetic-unavailable-test-session-key";
    let identity = Arc::new(Identity::new(pool.clone(), secret, CookieName::Secure).unwrap());
    let access = Access {
        identity: identity.clone(),
        limits: Arc::default(),
        proxies: Arc::new(network::Proxies::load().unwrap()),
    };
    let user = User { id: "me".into() };
    let app = website(&pool, &access, &identity)
        .merge(phone(&access, &identity))
        .with_state(pool.clone())
        .layer(Extension(Writer(Some(pool.clone()))))
        .layer(Extension(user))
        .layer(Extension(AppSession::for_tests()))
        .layer(Extension(bootstrap::Account(serde_json::json!({}))));
    let mut wrong = vec![];
    let mut asked = 0;
    // The list has too short a word for these two, so that nobody asks a provider. Here
    // the database is asked first, and that is where it ends.
    let foods = [
        "/api/nutrition/foods/search?q=rice",
        "/api/v1/nutrition/foods?q=rice",
    ];
    let listed = include_str!("../../tests/direct/reads.txt").lines();
    let listed = listed.filter_map(|line| line.split(' ').next());
    for path in listed.filter(|p| p.starts_with('/')).chain(foods) {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        let reply = app.clone().oneshot(request).await.unwrap();
        let mut others = OTHERS.iter().flat_map(|(_, starts)| *starts);
        let other = !foods.contains(&path)
            && others.any(|start| match start.strip_prefix('=') {
                Some(whole) => path.split('?').next() == Some(whole),
                None => path.starts_with(start),
            });
        let safe = reply.status() == StatusCode::SERVICE_UNAVAILABLE
            && reply.headers().contains_key(header::RETRY_AFTER);
        asked += 1;
        if safe == other {
            wrong.push(format!("{} {path}", reply.status()));
        }
    }
    assert!(wrong.is_empty() && asked > 200, "{asked} {wrong:#?}");
}
