//! Connecting a service: the visit to its page and the way back.
use crate::site::{CALENDAR, KEY, PERSON, SERVICES, Site, difference};
use kamille_api::{integration_key::Key, origin};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::atomic::Ordering::Relaxed,
    time::{Duration, Instant},
};

/// A visit to the page of a service where a person allows the connection.
struct Visit {
    service: &'static str,
    state: String,
    cookies: String,
    challenge: Option<String>,
}
impl Visit {
    async fn start(site: &Site, service: &'static str) -> Self {
        let route = format!("GET /api/integrations/{service}/connect");
        let (status, headers, body) = site.ask("new", &route).await;
        assert_eq!(status, 302, "{service} {body}");
        let page = url::Url::parse(headers["location"].to_str().unwrap()).unwrap();
        let sent: BTreeMap<_, _> = page.query_pairs().into_owned().collect();
        assert_eq!(sent["client_id"], "synthetic-id");
        assert_eq!(sent["redirect_uri"], origin::callback(service));
        let mut cookies = vec![];
        for cookie in headers.get_all("set-cookie") {
            let cookie = cookie.to_str().unwrap();
            assert!(cookie.contains("; HttpOnly;") && cookie.ends_with("; Secure"));
            cookies.push(cookie.split(';').next().unwrap());
        }
        Self {
            service,
            state: sent["state"].clone(),
            cookies: cookies.join("; "),
            challenge: sent.get("code_challenge").cloned(),
        }
    }
    /// The browser comes back. Returns where Kamille sends it.
    async fn finish(&self, site: &Site, who: &str, cookies: &str) -> String {
        let Self { service, state, .. } = self;
        let more = match *service {
            "hardcover" => "&iss=https://api.hardcover.app",
            "strava" => "&scope=read,activity:read_all",
            _ => "",
        };
        let route = format!(
            "GET /api/integrations/{service}/callback?code=new-{service}-code&state={state}{more}"
        );
        let mut request = site.request(who, &route);
        if !cookies.is_empty() {
            request = request.header("cookie", cookies);
        }
        let reply = request.send().await.unwrap();
        assert_eq!(reply.status(), 302, "{service}");
        let location = reply.headers()["location"].to_str().unwrap();
        location.replace("/dashboard/integrations?", "")
    }
    /// What the service gets for the code: it, the app's own name and password,
    /// where the browser came back to and the secret that only the browser had.
    fn exchange(&self) -> String {
        let service = self.service;
        let token = match service {
            "github" => "github.com/login/oauth/access_token",
            "google-calendar" => "oauth2.googleapis.com/token",
            "hardcover" => "api.hardcover.app/oauth2/token",
            "spotify" => "accounts.spotify.com/api/token",
            "strava" => "www.strava.com/oauth/token",
            "todoist" => "api.todoist.com/oauth/access_token",
            "whoop" => "api.prod.whoop.com/oauth/oauth2/token",
            _ => unreachable!(),
        };
        let mut sent = format!("POST {token} new-{service}-code by the app");
        if service != "strava" {
            sent += &format!(" from {}", origin::callback(service));
        }
        if matches!(service, "google-calendar" | "hardcover") {
            sent += &format!(" for {}", self.challenge.as_ref().unwrap());
        }
        sent
    }
}

/// The connection is there once, belongs to the person at the service and has
/// the keys that the service gave, encrypted.
async fn linked(site: &Site, service: &str) -> uuid::Uuid {
    type Account = (uuid::Uuid, String, Option<String>, Option<Vec<String>>);
    type Keys = (
        String,
        String,
        Option<String>,
        Option<String>,
        String,
        Option<bool>,
    );
    let accounts: Vec<Account> = sqlx::query_as("SELECT id,status,external_account_id,scopes FROM public.integration_accounts WHERE user_id='new' AND provider_slug=$1")
        .bind(service)
        .fetch_all(&site.owner)
        .await
        .unwrap();
    let [(id, status, person, scopes)] = accounts.as_slice() else {
        panic!("{service} {accounts:?}")
    };
    assert_eq!(status, "connected", "{service}");
    let hevy = service == "hevy";
    assert_eq!(*person, (!hevy).then(|| PERSON.to_string()), "{service}");
    let given: Option<Vec<&str>> = match service {
        "hevy" => None,
        "github" => Some(vec![]),
        "google-calendar" => Some(CALENDAR.split(' ').collect()),
        "strava" => Some(vec!["read", "activity:read", "activity:read_all"]),
        _ => Some(vec!["given"]),
    };
    let scopes = scopes
        .as_ref()
        .map(|s| s.iter().map(String::as_str).collect());
    assert_eq!(scopes, given, "{service}");
    let keys: Vec<Keys> = sqlx::query_as("SELECT access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv,kind,expires_at BETWEEN now()+interval '110 minutes' AND now()+interval '2 hours' FROM public.integration_credentials WHERE account_id=$1 AND deleted_at IS NULL")
        .bind(id)
        .fetch_all(&site.owner)
        .await
        .unwrap();
    let [(access, iv, refresh, nonce, kind, expires)] = keys.as_slice() else {
        panic!("{service} has {} keys", keys.len())
    };
    let key = Key::parse(KEY).unwrap();
    let access = key.open(access, iv);
    let refresh = refresh
        .as_ref()
        .map(|r| key.open(r, nonce.as_ref().unwrap()).unwrap());
    assert_eq!(access, Some(format!("new-{service}-access")));
    assert_eq!(refresh, (!hevy).then(|| format!("new-{service}-refresh")));
    assert_eq!(*expires, (!hevy).then_some(true), "{service}");
    assert_eq!(kind, if hevy { "api_key" } else { "oauth" });
    *id
}

/// Some services are read as soon as they are connected. Wait until that has
/// ended, which here is a refusal by the service or an empty calendar.
async fn first_sync(site: &Site, id: uuid::Uuid, runs: i64) {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let found: (i64, i64) = sqlx::query_as("SELECT count(*),(SELECT count(*) FROM public.kamille_api_sync_jobs)+count(*) FILTER(WHERE status='running') FROM public.integration_sync_runs WHERE account_id=$1")
            .bind(id)
            .fetch_one(&site.owner)
            .await
            .unwrap();
        if found == (runs, 0) {
            return;
        }
        assert!(Instant::now() < until, "{found:?} instead of {runs} syncs");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn a_connection_is_made_once() {
    let site = Site::start(true).await;
    let mut own = vec!["\"new\"".to_owned()];
    for service in SERVICES.into_iter().chain(["google-calendar"]) {
        let before = site.rows().await;
        if service == "hevy" {
            // No page to visit: the person gives a key, and Hevy has to take it.
            for (key, status) in [("new-hevy-other", 400), ("new-hevy-access", 200)] {
                let changed = difference(&own, &before, &site.rows().await);
                assert_eq!(changed, [""; 0], "before {key}");
                let request = site.request("new", "POST /api/integrations/hevy/connect");
                let reply = request.json(&json!({"apiKey":key})).send().await.unwrap();
                assert_eq!(reply.status(), status, "{key}");
                let asked = format!("GET api.hevyapp.com/v1/workouts {key}");
                assert_eq!(site.outside.take()[0], asked);
            }
        } else {
            let failed = format!("error={service}");
            // A link on another website opens the page with the button instead.
            let route = format!("GET /api/integrations/{service}/connect");
            let visit = site.request("new", &route);
            let visit = visit.header("sec-fetch-site", "cross-site");
            let reply = visit.send().await.unwrap();
            assert_eq!(reply.status(), 302, "{service}");
            let page = format!("/dashboard/integrations#{service}");
            assert_eq!(reply.headers()["location"], page);
            assert!(!reply.headers().contains_key("set-cookie"), "{service}");
            // Another account can't finish it, and ends it for the first one too.
            let visit = Visit::start(&site, service).await;
            let other = visit.finish(&site, "web", &visit.cookies).await;
            assert_eq!(other, "error=other-account", "{service}");
            assert_eq!(visit.finish(&site, "new", &visit.cookies).await, failed);
            // A link from elsewhere comes without the cookie of this browser.
            let visit = Visit::start(&site, service).await;
            assert_eq!(visit.finish(&site, "new", "").await, failed);
            assert_eq!(site.outside.take(), [""; 0], "{service}");
            let changed = difference(&own, &before, &site.rows().await);
            assert_eq!(changed, [""; 0], "{service}");

            let codes = |sent: Vec<String>| -> Vec<String> {
                sent.into_iter().filter(|s| s.contains("-code")).collect()
            };
            let visit = if service == "github" {
                // Allowed, but the app is on no repository yet.
                let next = visit.finish(&site, "new", &visit.cookies).await;
                assert_eq!(
                    next,
                    "https://github.com/apps/kamille-test/installations/new"
                );
                assert_eq!(codes(site.outside.take()), [visit.exchange()]);
                let id = linked(&site, service).await;
                first_sync(&site, id, 1).await;
                site.outside.installed.store(true, Relaxed);
                Visit::start(&site, service).await
            } else {
                visit
            };
            let next = visit.finish(&site, "new", &visit.cookies).await;
            assert_eq!(next, format!("connected={service}"));
            // The same address again, as after a reload.
            assert_eq!(visit.finish(&site, "new", &visit.cookies).await, failed);
            assert_eq!(codes(site.outside.take()), [visit.exchange()]);
        }
        let id = linked(&site, service).await;
        own.push(id.to_string());
        let changed = difference(&own, &before, &site.rows().await);
        for table in [
            "integration_accounts",
            "integration_credentials",
            "integration_sync_state",
        ] {
            assert!(
                changed.contains(&format!("+ {table}")),
                "{service} {changed:?}"
            );
        }
        let runs = match service {
            "github" => 2,
            "google-calendar" | "hardcover" | "todoist" => 1,
            _ => 0,
        };
        first_sync(&site, id, runs).await;
        site.outside.take();
    }
    let states: i64 = sqlx::query_scalar("SELECT count(*) FROM public.verification")
        .fetch_one(&site.owner)
        .await
        .unwrap();
    assert_eq!(states, 0, "every visit can end once");
    assert_eq!(*site.lost.lock().unwrap(), 0);
}
