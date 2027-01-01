//! Asks every GET behind the sign-in while the database has no free connection. Each
//! has to say that it can be sent again. `tests/direct/reads.txt` has an address for
//! every route.
use super::*;
use kamille_api::identity::CookieName;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

/// What answers something else, and why. Each is one address of `reads.txt` up to the
/// `?`, and so one route. A new route beside it is not covered. An entry that says it
/// after all, or that is not in `reads.txt`, fails the test too.
const OTHERS: &[(&str, &[&str])] = &[
    (
        "These do not say it yet: connections, integrations and the calendar",
        &[
            "/api/calendar/events",
            "/api/integrations/accounts",
            "/api/integrations/apple-health",
            // These three look at the database only when GitHub is set up.
            "/api/integrations/github/activity",
            "/api/integrations/github/available",
            "/api/v1/github/activity",
            "/api/integrations/github/sharing",
            "/api/integrations/google-calendar/calendars",
            "/api/integrations/providers",
            "/api/integrations/strava/stored",
            "/api/integrations/sync-history",
            "/api/v1/apple-health",
            "/api/v1/connections",
            "/api/v1/connections/syncs",
            "/api/v1/fitness/connections",
            "/api/v1/fitness/connections/whoop/syncs",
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
            "/api/integrations/spotify/playlist-search",
            "/api/notifications/fixture",
            "/api/nutrition/food-pictures/search",
            "/api/nutrition/foods/search",
            "/api/reading/catalog",
            "/api/v1/about",
            "/api/v1/nutrition/foods",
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
            "/api/integrations/google-calendar/callback",
            "/api/integrations/google-calendar/connect",
            "/api/integrations/hardcover/callback",
            "/api/integrations/hardcover/connect",
            "/api/integrations/spotify/callback",
            "/api/integrations/spotify/connect",
            "/api/integrations/strava/callback",
            "/api/integrations/strava/connect",
            "/api/integrations/strava/webhook/callback",
            "/api/integrations/todoist/callback",
            "/api/integrations/todoist/connect",
            "/api/integrations/whoop/callback",
            "/api/integrations/whoop/connect",
        ],
    ),
    (
        "They are not in these two routers. The tests in tests/direct/busy*.rs ask them",
        &[
            "/api/dashboard/bootstrap",
            "/api/files/c5010000-0000-4000-8000-000000000001/view",
            "/api/profile/address",
            "/api/social/profile/reads_friend",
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
            "/api/v1/nutrition/entries/c5050000-0000-4000-8000-000000000002/picture-candidates",
            "/api/v1/nutrition/photo-uploads",
            "/api/v1/posts/workout:c5040000-0000-4000-8000-000000000002",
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
    let others: Vec<_> = OTHERS.iter().flat_map(|(_, list)| *list).copied().collect();
    let mut missing = others.clone();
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
        let address = path.split('?').next().unwrap();
        let other = !foods.contains(&path) && others.contains(&address);
        if other {
            missing.retain(|other| *other != address);
        }
        let safe = reply.status() == StatusCode::SERVICE_UNAVAILABLE
            && reply.headers().contains_key(header::RETRY_AFTER);
        asked += 1;
        if safe == other {
            wrong.push(format!("{} {path}", reply.status()));
        }
    }
    assert!(missing.is_empty(), "not in reads.txt: {missing:#?}");
    assert!(wrong.is_empty() && asked > 200, "{asked} {wrong:#?}");
}
