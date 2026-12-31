use super::{ORIGIN, URL, check};
use reqwest::Client;
use serde_json::{Value, json};

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let get = |path: &str| client.get(format!("{URL}{path}")).header("cookie", cookie);
    let post = |path: &str| {
        client
            .post(format!("{URL}{path}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    for path in [
        "/api/profile/get-accounts",
        "/api/oauth/grants",
        "/api/integrations/github/sharing",
        "/api/integrations/apple-health",
        "/api/integrations/spotify/feed",
    ] {
        check(get(path), 200).await;
        check(client.get(format!("{URL}{path}")).bearer_auth(token), 401).await;
    }
    let first = check(get("/api/notifications?limit=1"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(first["items"], json!([]));
    assert_eq!(first["unreadCount"], 3);
    let mobile = |query: &str| {
        client
            .get(format!("{URL}/api/v1/notifications{query}"))
            .bearer_auth(token)
    };
    check(mobile("?cursor=bogus"), 422).await;
    let page = check(mobile("?limit=100"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(page["unreadCount"], 1);
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["type"], "moderation");
    assert_eq!(page["items"][0]["target"], Value::Null);
    let cursor = first["nextCursor"].as_str().unwrap();
    let second = check(get(&format!("/api/notifications?cursor={cursor}")), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(second["unreadCount"], 2);
    assert_eq!(second["items"].as_array().unwrap().len(), 2);
    assert_eq!(second["items"][0]["title"], "Google Calendar sync failed");
    assert_eq!(
        second["items"][0]["action"],
        json!({"type":"retrySync","provider":"google-calendar"})
    );
    assert_eq!(
        second["items"][1]["title"],
        "Your post was hidden from other people"
    );
    assert_eq!(second["items"][1]["href"], Value::Null);
    assert_eq!(second["nextCursor"], Value::Null);
    check(
        get(&format!("/api/notifications?cursor={}", "!".repeat(60))),
        200,
    )
    .await;
    check(
        post("/api/notifications/summary").json(&json!({"period":"once"})),
        400,
    )
    .await;
    check(
        post("/api/notifications/summary").json(&json!({"period":"weekly"})),
        403,
    )
    .await;
    check(
        post("/api/notifications/summary").json(&json!({"period":"weekly"})),
        429,
    )
    .await;
    check(
        post("/api/integrations/hevy/connect")
            .json(&json!({"apiKey":"synthetic-key","userId":"auth-linked"})),
        200,
    )
    .await;
    let path = "/api/notifications/read";
    check(post(path).json(&json!({"ids":[]})), 400).await;
    for _ in 0..2 {
        let result = check(
            post(path).json(&json!({"all":true,"userId":"auth-provider"})),
            200,
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
        assert_eq!(result, json!({"unreadCount":0}));
    }
    let notices = check(get("/api/settings/notifications"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        notices["account"],
        json!({"email":"auth-parity@example.test","emailVerified":true})
    );
    assert_eq!(notices["summaryTrouble"], Value::Null);
    let update = |s: &str| {
        client
            .put(format!("{URL}/api/settings/timezone"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
            .json(&json!({"timeZone":s}))
    };
    check(update("+02:00"), 400).await;
    for expected in [true, false] {
        let changed = check(update(" europe/paris "), 200)
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(
            changed,
            json!({"timeZone":"Europe/Paris","changed":expected})
        );
    }
    let social = "/api/settings/social";
    check(
        post(social).json(&json!({"profile_visibility":"private","website":"javascript:bad"})),
        400,
    )
    .await;
    let website = |n: usize| format!("https://example.test/{}", "a".repeat(n - 21));
    for (length, status) in [(2049, 400), (2048, 200)] {
        let sent = json!({"profile_visibility":"private","website":website(length)});
        check(post(social).json(&sent), status).await;
    }
    // The spaces around it are not part of it, here and in the app.
    for (length, status) in [(2049, 400), (2048, 200)] {
        let sent = format!("  {}  ", website(length));
        let sent = json!({"profile_visibility":"private","website":sent});
        check(post(social).json(&sent), status).await;
    }
    let saved = check(get(social), 200).await.json::<Value>().await.unwrap();
    assert_eq!(saved["settings"]["website"], website(2048));
    check(post(social).json(&json!({"profile_visibility":"private","website":" https://example.test/path ","bio":"hello"})),200).await;
    let saved = check(get(social), 200).await.json::<Value>().await.unwrap();
    assert_eq!(saved["settings"]["website"], "https://example.test/path");
    let profile = "/api/profile/update";
    check(post(profile).json(&json!({"firstName":""})), 400).await;
    let fields = json!({"userId":"auth-provider","firstName":" Local ","username":"@@Alice","accountType":"admin"});
    let saved = check(post(profile).json(&fields), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(saved["user"]["name"], "Local Parity");
    assert_eq!(saved["user"]["username"], "alice");
    let refresh = check(get("/api/dashboard/bootstrap"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(refresh["user"]["id"], "auth-parity");
    assert_eq!(refresh["user"]["name"], "Local Parity");
    assert_ne!(refresh["user"]["accountType"], "admin");
    assert_eq!(refresh["storedTimeZone"], "Europe/Paris");
}

pub async fn health(client: &Client, token: &str) {
    let url = format!("{URL}/api/v1/apple-health");
    let connection = check(client.put(&url).bearer_auth(token), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let id = &connection["connectionId"];
    assert!(id.is_string());
    let sample = json!({"uuid":"0C0E6B0F-0B57-FF44-FE0B-7A2B1D0F6E03","kind":"quantity","type":"HKQuantityTypeIdentifierHeartRate","unit":"count/min","value":65,"start":"2026-02-21T08:40:20.123456789Z","source":0,"series":[[0,1,65]],"metadata":{"fixture":true,"bad":[]}});
    let body = json!({"connectionId":id,"sources":[{"name":"Fixture","bundleId":"fixture.test","device":{"model":"Simulator"}}],"samples":[sample,sample,{"uuid":"private","kind":"bad"}],"deleted":["private"]});
    let batch = || {
        client
            .post(format!("{url}/batches"))
            .bearer_auth(token)
            .json(&body)
    };
    let reply = check(batch(), 200).await.json::<Value>().await.unwrap();
    assert_eq!(reply["added"], 1);
    assert_eq!(reply["trimmed"][0]["path"], "metadata");
    assert_eq!(reply["rejected"].as_array().unwrap().len(), 2);
    assert!(!reply.to_string().contains("private"));
    assert_eq!(
        check(batch(), 200).await.json::<Value>().await.unwrap()["unchanged"],
        1
    );
    check(client.delete(&url).bearer_auth(token), 204).await;
    assert_eq!(
        check(batch(), 409).await.json::<Value>().await.unwrap()["error"]["code"],
        "not_connected"
    );
    check(client.put(&url).bearer_auth(token), 200).await;
    assert_eq!(
        check(batch(), 409).await.json::<Value>().await.unwrap()["error"]["code"],
        "connection_changed"
    );
    check(client.delete(&url).bearer_auth(token), 204).await;
}

/// "Download my data" over HTTP. What the archive holds is checked in
/// `public::export::rehearsal`; the storage of this server does not exist, so
/// no archive with photos is opened here.
pub async fn export(client: &Client, cookie: &str, other: &str) {
    const EXPORT: &str = "/api/account/export";
    let ask = |cookie: &str, photos: Value| {
        client
            .post(format!("{URL}{EXPORT}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
            .json(&json!({ "photos": photos }))
    };
    let guest = client.post(format!("{URL}{EXPORT}")).json(&json!({}));
    check(guest.header("origin", ORIGIN), 401).await;
    let stranger = client.post(format!("{URL}{EXPORT}")).json(&json!({}));
    check(stranger.header("cookie", cookie), 403).await;
    check(ask(cookie, json!("yes")), 400).await;

    let link = check(ask(cookie, json!(false)), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(link["expiresInSeconds"], 120);
    let open = |cookie: &str| {
        client
            .get(format!("{URL}{}", link["url"].as_str().unwrap()))
            .header("cookie", cookie)
    };
    check(open(""), 401).await;
    check(open(other), 404).await;
    check(open(cookie).header("sec-fetch-site", "cross-site"), 403).await;
    let archive = check(open(cookie), 200).await;
    assert_eq!(archive.headers()["content-type"], "application/zip");
    let bytes = archive.bytes().await.unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04") && bytes.len() > 1000);
    check(open(cookie), 404).await;

    for _ in 0..4 {
        check(ask(cookie, json!(true)), 200).await;
    }
    let limited = check(ask(cookie, json!(false)), 429).await;
    assert!(limited.headers().contains_key("retry-after"));
    check(ask(other, json!(false)), 200).await;
}
