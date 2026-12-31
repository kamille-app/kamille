//! Mobile contracts on the standalone public listener.
use super::{URL, check};
use reqwest::{Client, RequestBuilder, Response, header};
use serde_json::{Value, json};

async fn response(request: RequestBuilder, status: u16) -> Response {
    let reply = check(request, status).await;
    assert!(!reply.headers().contains_key(header::SET_COOKIE));
    assert!(!reply.headers().contains_key("x-kamille-write"));
    reply
}

async fn body(request: RequestBuilder, status: u16) -> Value {
    response(request, status).await.json().await.unwrap()
}

async fn replay(request: RequestBuilder, status: u16) -> Response {
    let reply = response(request, status).await;
    assert_eq!(reply.headers()["idempotency-replayed"], "true");
    reply
}

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let url = |path: &str| format!("{URL}/api/v1/{path}");
    let get = |path: &str| client.get(url(path)).bearer_auth(token);
    let read = |path: &str| body(get(path), 200);

    for request in [
        client.get(url("me")).header("cookie", cookie),
        client.get(url("books/1914531121")).bearer_auth("invalid"),
        client
            .get(url("tasks/sync"))
            .header("x-kamille-user", "auth-parity"),
    ] {
        let rejected = response(request, 401).await;
        assert_eq!(rejected.headers()[header::WWW_AUTHENTICATE], "Bearer");
        assert_eq!(
            rejected.json::<Value>().await.unwrap()["error"]["code"],
            "unauthorized"
        );
    }

    let me = body(get("me").header("x-kamille-user", "auth-provider"), 200).await;
    assert_eq!(me["id"], "auth-parity");
    assert_eq!(me["username"], "alice");
    assert_eq!(me["timeZone"], "Europe/Paris");
    assert!(me.get("email").is_none());

    let settings = body(
        get("settings")
            .header("x-kamille-user", "auth-provider")
            .header("x-kamille-providers", "111"),
        200,
    )
    .await;
    assert_eq!(settings["account"]["email"], "auth-parity@example.test");
    assert!(settings["account"]["isEmailVerified"].is_boolean());
    let connections = settings["connections"].as_array().unwrap();
    assert!(
        connections
            .iter()
            .all(|e| e["service"] != "google-calendar")
    );
    assert!(connections.iter().any(|e| e["service"] == "spotify"));
    assert!(settings["storage"]["groups"].is_array());

    let keyed = |path: &str, n: u32| {
        client.put(url(path)).bearer_auth(token).header(
            "Idempotency-Key",
            format!("f3ffc45a-2def-47e1-85b1-{n:012}"),
        )
    };
    let register = || {
        keyed("push/device", 1).json(&json!({"token":"42".repeat(32),"environment":"development"}))
    };
    let device = body(register(), 200).await;
    assert_eq!(device["isRegistered"], true);
    assert_eq!(device["environment"], "development");
    assert!(device["isAvailable"].is_boolean());
    assert!(device.get("token").is_none());
    assert_eq!(device, read("push/device").await);
    replay(register(), 200).await;
    response(
        client
            .delete(url("push/device"))
            .bearer_auth(token)
            .header("Idempotency-Key", "f3ffc45a-2def-47e1-85b1-000000000002"),
        204,
    )
    .await;
    assert_eq!(read("push/device").await["isRegistered"], false);
    let save = || {
        keyed("settings/weather/place?timeZone=Europe/Oslo", 3)
            .json(&json!({"name":" Oslo ","latitude":59.9,"longitude":10.7}))
    };
    let weather = body(save(), 200).await;
    assert_eq!(weather["place"]["name"], "Oslo");
    assert_eq!(read("settings").await["weather"], weather);
    replay(save(), 200).await;
    response(
        keyed("settings/weather/place", 4)
            .json(&json!({"name":"Oslo","latitude":100,"longitude":10})),
        422,
    )
    .await;

    let patch = |path: &str, n: u32| {
        client.patch(url(path)).bearer_auth(token).header(
            "Idempotency-Key",
            format!("ac18202c-fd31-428c-9a97-{n:012}"),
        )
    };
    let update = || {
        patch("me",1).json(&json!({"bio":" Hello ","units":{"temperature":"fahrenheit","weight":"lbs"},"timeZone":"Europe/Oslo"}))
    };
    let updated = body(update(), 200).await;
    assert_eq!(updated["bio"], "Hello");
    assert_eq!(updated["units"]["weight"], "lbs");
    assert_eq!(updated["units"]["temperature"], "fahrenheit");
    assert_eq!(updated["timeZone"], "Europe/Oslo");
    replay(update(), 200).await;
    assert_eq!(read("home").await["week"]["timeZone"], "Europe/Oslo");
    body(
        patch("me", 4).json(&json!({"timeZone":"Europe/Paris"})),
        200,
    )
    .await;
    response(patch("me", 1).json(&json!({"bio":"other"})), 409).await;
    response(patch("me", 2).json(&json!({"username":"@"})), 422).await;
    let website = |n: usize| format!("https://example.test/{}", "a".repeat(n - 21));
    let long = response(patch("me", 5).json(&json!({"website":website(2049)})), 422).await;
    let long = long.json::<Value>().await.unwrap();
    assert_eq!(long["error"]["issues"][0]["path"], "website");
    let saved = body(
        patch("me", 6).json(&json!({"website":format!("  {}  ",website(2048))})),
        200,
    )
    .await;
    assert_eq!(saved["website"], website(2048));
    // A longer one from before stays readable, and other fields can change.
    let writer = sqlx::PgPool::connect(&super::database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    sqlx::query(
        "SELECT public.kamille_api_direct_settings('auth-parity',gen_random_uuid(),'social',$1)",
    )
    .bind(json!({"profileVisibility":"private","bio":null,"location":null,"website":website(3000)}))
    .execute(&writer)
    .await
    .unwrap();
    writer.close().await;
    assert_eq!(read("me").await["website"], website(3000));
    let kept = body(patch("me", 7).json(&json!({"bio":"Hello"})), 200).await;
    assert_eq!(kept["website"], website(3000));
    body(patch("me", 8).json(&json!({"website":null})), 200).await;
    let prior = read("settings").await["privacy"].clone();
    let next = if prior["profileVisibility"] == "public" {
        "friends"
    } else {
        "public"
    };
    let privacy = || patch("settings/privacy", 3);
    let refused = body(
        privacy().json(&json!({"profileVisibility":next,"github":{"shareTotals":true}})),
        409,
    )
    .await;
    assert_eq!(refused["error"]["service"], "github");
    assert_eq!(read("settings").await["privacy"], prior);
    // Failure must not consume a receipt.
    let consent = || {
        privacy().json(&json!({"profileVisibility":next,"recipes":{"defaultVisibility":"friends"},"moviesAndTv":{"defaultVisibility":"private"}}))
    };
    let changed = body(consent(), 200).await;
    assert_eq!(changed["profileVisibility"], next);
    assert_eq!(changed["recipes"]["defaultVisibility"], "friends");
    assert_eq!(changed, read("settings").await["privacy"]);
    replay(consent(), 200).await;

    for path in [
        "ai-apps",
        "connector-tokens",
        "connections/syncs?include=all",
        "connections/syncs?service=spotify",
        "books/syncs",
        "fitness/connections",
        "fitness/connections/strava/syncs",
    ] {
        let page = read(path).await;
        assert!(page["items"].is_array(), "{path}");
    }
    for key in [
        "cursor=bad",
        "include=invalid",
        "service=google-calendar",
        "limit=0",
    ] {
        let error = body(get(&format!("connections/syncs?{key}")), 422).await;
        assert_eq!(
            error["error"]["issues"][0]["path"],
            key.split_once('=').unwrap().0
        );
    }
    let page = read("connections").await;
    let rows = page["items"].as_array().unwrap();
    assert_eq!(rows.len(), connections.len());
    for (entry, summary) in rows.iter().zip(connections) {
        assert_eq!(entry["service"], summary["service"]);
        assert_eq!(entry["state"], summary["state"]);
        assert!(entry["canSync"].is_boolean());
        assert!(entry["isSyncing"].is_boolean());
    }
    for (path, code) in [
        ("connections/todoist/sync", "not_connected"),
        ("fitness/connections/whoop/sync", "not_connected"),
        ("fitness/connections/spotify/sync", "not_found"),
    ] {
        let status = if code == "not_found" { 404 } else { 409 };
        let result = body(client.post(url(path)).bearer_auth(token), status).await;
        assert_eq!(result["error"]["code"], code);
    }
    let task = read("tasks/30000000-0000-4000-8000-000000000001").await;
    assert_eq!(task["task"]["id"], "30000000-0000-4000-8000-000000000001");
    assert_eq!(task["task"]["title"], "Water plants");
    assert_eq!(task["task"]["due"]["date"], "2026-05-10");
    let foreign = get("tasks/30000000-0000-4000-8000-000000000002");
    assert_eq!(body(foreign, 404).await["error"]["code"], "not_found");

    // A cursorless sync returns the initial snapshot.
    let sync = read("tasks/sync").await;
    assert_eq!(sync["reset"], true);
    assert_eq!(sync["hasMore"], false);
    assert!(sync["cursor"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(
        sync["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == task["task"]["id"])
    );

    let book = read("books/1914531121").await;
    assert_eq!(book["id"], "1914531121");
    assert_eq!(book["title"], "Rust test book");
    assert_eq!(book["status"], "want_to_read");
    let shelf = read("books").await;
    let home = read("home?timeZone=US/Eastern").await;
    assert_eq!(home["week"]["timeZone"], "US/Eastern");
    assert_eq!(
        home["week"],
        read("training-week?timeZone=US/Eastern").await
    );
    assert_eq!(read("home").await["week"]["timeZone"], "Europe/Paris");
    let bad = body(get("home?timeZone=Never/Here"), 422).await;
    assert_eq!(bad["error"]["issues"][0]["path"], "timeZone");
    let bad = body(get("training-week?date=oops&timeZone=Bad%20Zone"), 422).await;
    assert_eq!(bad["error"]["issues"].as_array().unwrap().len(), 2);
    let github = read("github/activity").await;
    assert_eq!(github["connection"]["service"], "github");
    assert_eq!(github["connection"]["state"], "not_connected");
    assert!(github["activity"].is_null());
    let media = read("home/media").await;
    for (suffix, id) in [(1, "1914531122"), (2, "1914531123")] {
        let detail = read(&format!("books/{id}")).await;
        for item in [
            &detail,
            shelf["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|b| b["id"] == id)
                .unwrap(),
            media["books"]["reading"]
                .as_array()
                .unwrap()
                .iter()
                .find(|b| b["id"] == id)
                .unwrap(),
        ] {
            assert_eq!(
                item["coverId"],
                format!("41000000-0000-4000-8000-00000000000{suffix}")
            );
            if suffix == 1 {
                let url = item["coverUrl"].as_str().unwrap();
                assert!(url.contains("/covers/parity-1.jpg?") && url.contains("X-Amz-Signature="));
            } else {
                assert_eq!(item["coverUrl"], Value::Null);
            }
        }
    }
    let counts = read("watching/counts").await;
    assert_eq!(counts["movie"]["watched"], 0);
    assert_eq!(counts["tv"]["watching"], 0);
    let connection = read("music/connection").await;
    assert_eq!(connection["status"], "connected");
    assert_eq!(connection["canReadLikedSongs"], true);
    let top = read("music/top").await;
    assert_eq!(top["tracks"][0]["rank"], 5);
    assert_eq!(top["artists"][0]["rank"], 8);
    let summary = read("music/summary").await;
    assert_eq!(summary["topTracks"], top["tracks"]);
    assert_eq!(summary["topArtists"], top["artists"]);
    let plays = read("music/plays").await;
    assert_eq!(plays["items"][0]["title"], "Synthetic");
    assert_eq!(plays["items"][0]["artists"][0]["name"], "Élodie");
    assert!(!plays.to_string().contains("never-return"));

    sharing(client, cookie, token).await;
    label(client, cookie, token).await;
    water(client, token).await;
}

async fn label(client: &Client, cookie: &str, token: &str) {
    const ID: &str = "a1010000-0000-4000-8000-000000000001";
    let labels = format!("{URL}/api/v1/tasks/labels");
    let detail = format!("{labels}/{ID}");
    let post = || {
        client
            .post(&labels)
            .header("idempotency-key", "a1010000-0000-4000-8000-000000000002")
            .json(&json!({"id":ID,"name":"mobile-smoke"}))
    };
    let denied = body(post().header("cookie", cookie), 401).await;
    assert_eq!(denied["error"]["code"], "unauthorized");
    let create = || post().bearer_auth(token);
    let made = body(create(), 201).await;
    assert_eq!(made["id"], ID);
    assert_eq!(made["name"], "mobile-smoke");
    let edit = client
        .patch(&detail)
        .bearer_auth(token)
        .header("idempotency-key", "a1010000-0000-4000-8000-000000000003")
        .json(&json!({"version":made["version"],"isFavorite":true}));
    let edited = body(edit, 200).await;
    assert_eq!(edited["isFavorite"], true);
    // A retry returns the current projection, even though the original was a POST.
    assert_eq!(
        replay(create(), 201).await.json::<Value>().await.unwrap(),
        edited
    );
    let get = || client.get(&detail).bearer_auth(token);
    assert_eq!(body(get(), 200).await["label"], edited);
    let delete = client
        .delete(&detail)
        .bearer_auth(token)
        .header("idempotency-key", "a1010000-0000-4000-8000-000000000004");
    response(delete, 204).await;
    assert_eq!(body(get(), 404).await["error"]["code"], "not_found");
}

async fn water(client: &Client, token: &str) {
    const ID: &str = "a1020000-0000-4000-8000-000000000001";
    let base = format!("{URL}/api/v1/nutrition");
    let day = || {
        body(
            client
                .get(format!("{base}/days/2026-05-10"))
                .bearer_auth(token),
            200,
        )
    };
    let before = day().await;
    let log = json!({"id":ID,"date":"2026-05-10","time":"09:15","volumeMl":235.5});
    let post = || client.post(format!("{base}/water")).bearer_auth(token);
    let keyed = || post().header("idempotency-key", "a1020000-0000-4000-8000-000000000002");
    let missing = body(post().json(&log), 422).await;
    assert_eq!(missing["error"]["issues"][0]["path"], "Idempotency-Key");
    let first = response(keyed().json(&log), 201).await;
    assert!(!first.headers().contains_key("idempotency-replayed"));
    assert_eq!(first.json::<Value>().await.unwrap(), log);
    assert_eq!(
        replay(keyed().json(&log), 201)
            .await
            .json::<Value>()
            .await
            .unwrap(),
        log
    );
    let mut changed = log.clone();
    changed["volumeMl"] = json!(500);
    let conflict = body(keyed().json(&changed), 409).await;
    assert_eq!(conflict["error"]["code"], "idempotency_key_reused");
    let after = day().await;
    assert_eq!(after["fluid"]["water"], json!([log]));
    assert_eq!(after["fluid"]["waterMl"], 235.5);
    let delete = || {
        client
            .delete(format!("{base}/water/{ID}"))
            .bearer_auth(token)
            .header("idempotency-key", "a1020000-0000-4000-8000-000000000003")
    };
    response(delete(), 204).await;
    replay(delete(), 204).await;
    assert_eq!(day().await["fluid"], before["fluid"]);
}

async fn sharing(client: &Client, cookie: &str, token: &str) {
    let patch = |key: &str| {
        client
            .patch(format!("{URL}/api/v1/music/feed-sharing"))
            .bearer_auth(token)
            .header("idempotency-key", key)
    };
    let key = "a1330000-0000-4000-8000-000000000001";
    let bad = body(patch(key).json(&json!({"sharesPlaylists":"no"})), 422).await;
    assert_eq!(
        bad["error"]["issues"][0],
        json!({"path":"sharesPlaylists","message":"must be boolean"})
    );
    let data = json!({"sharesPlaylists":true,"sharesLikedSongs":false});
    let initial = body(patch(key).json(&data), 200).await;
    assert_eq!(
        initial,
        json!({"sharesPlaylists":true,"sharesLikedSongs":false,"likedSongsFollowPlaylists":false})
    );
    let changed = body(patch(key).json(&json!({"sharesLikedSongs":true})), 409).await;
    assert_eq!(changed["error"]["code"], "idempotency_key_reused");
    let web = client
        .post(format!("{URL}/api/integrations/spotify/feed"))
        .header("cookie", cookie)
        .header("origin", super::ORIGIN)
        .json(&json!({"enabled":false,"likedSongsEnabled":true}));
    check(web, 200).await;
    let current = replay(patch(key).json(&data), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        current,
        json!({"sharesPlaylists":false,"sharesLikedSongs":true,"likedSongsFollowPlaylists":false})
    );
    let disable = body(
        patch("a1330000-0000-4000-8000-000000000002").json(&json!({"sharesLikedSongs":false})),
        200,
    )
    .await;
    assert_eq!(disable["sharesLikedSongs"], false);
}

// Reuse the same keys across two authenticated accounts, then race two
// retries and lose the first answer. No receipt can authorize another user.
pub async fn separate_receipts(client: &Client, owner: &str, other: &str) {
    use uuid::Uuid;
    let url = format!("{URL}/api/v1/tasks/labels");
    let key = Uuid::new_v4();
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let create = |token: &str, id: Uuid, name: &str| {
        client
            .post(&url)
            .bearer_auth(token)
            .header("idempotency-key", key.to_string())
            .json(&json!({"id":id,"name":name,"userId":"auth-provider"}))
    };
    let add = || create(owner, first, "first-owner");
    let (a, b) = tokio::join!(response(add(), 201), response(add(), 201));
    assert_ne!(
        a.headers().contains_key("idempotency-replayed"),
        b.headers().contains_key("idempotency-replayed")
    );
    drop((a, b));
    let made = replay(add(), 201).await.json::<Value>().await.unwrap();
    assert_eq!(made["id"], json!(first));
    let independent = response(create(other, second, "second-owner"), 201).await;
    assert!(!independent.headers().contains_key("idempotency-replayed"));
    assert_eq!(
        independent.json::<Value>().await.unwrap()["id"],
        json!(second)
    );
    let edit_key = Uuid::new_v4();
    let patch = |token: &str, version: Value| {
        client
            .patch(format!("{url}/{first}"))
            .bearer_auth(token)
            .header("idempotency-key", edit_key.to_string())
            .json(&json!({"version":version,"isFavorite":true}))
    };
    let foreign = body(patch(other, made["version"].clone()), 404).await;
    assert_eq!(foreign["error"]["code"], "not_found");
    assert!(foreign["error"].get("current").is_none());
    let stale = body(patch(owner, json!(9999)), 409).await;
    assert_eq!(stale["error"]["code"], "version_conflict");
    assert_eq!(stale["error"]["current"], made);
    let updated = body(patch(owner, made["version"].clone()), 200).await;
    assert_eq!(updated["isFavorite"], true);
    assert_eq!(
        replay(add(), 201).await.json::<Value>().await.unwrap(),
        updated
    );
    let remove_key = Uuid::new_v4();
    let delete = |token: &str, id: Uuid| {
        client
            .delete(format!("{url}/{id}"))
            .bearer_auth(token)
            .header("idempotency-key", remove_key.to_string())
    };
    response(delete(other, first), 404).await;
    for (token, id) in [(owner, first), (other, second)] {
        response(delete(token, id), 204).await;
        replay(delete(token, id), 204).await;
        response(client.get(format!("{url}/{id}")).bearer_auth(token), 404).await;
    }
}
