use super::{ORIGIN, URL, check};
use reqwest::{Client, Method};

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let web = |method: Method, path: &str| {
        client
            .request(method, format!("{URL}/api/{path}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    for path in [
        "reading/catalog",
        "reading/entries",
        "watching/entries",
        "watching/sharing",
    ] {
        check(web(Method::GET, path), 200).await;
    }
    for path in [
        "reading/search?q=",
        "watching/search?q=%00",
        "watching/search?q=test&kind=music",
        "watching/entries?kind=bad",
    ] {
        check(web(Method::GET, path), 400).await;
    }
    for path in [
        "reading/imports/bad",
        "watching/imports/bad",
        "watching/titles/bad",
        "watching/movies/bad/credits",
        "reading/entries/bad",
        "watching/entries/bad",
    ] {
        check(web(Method::GET, path), 404).await;
    }
    use serde_json::{Value, json};
    let post = |path: &str, d: Value| web(Method::POST, path).json(&d);
    let patch = |path: &str, d: Value| web(Method::PATCH, path).json(&d);
    let entry = "reading/entries/20170000-0000-4000-b000-000000000002";
    for path in ["reading/imports/upload", "watching/imports/upload"] {
        check(post(path, json!({"sizeBytes":10485761})), 400).await;
    }
    check(
        post(
            "reading/imports",
            json!({"uploadId":"20170000-0000-4000-b000-000000000002"}),
        ),
        410,
    )
    .await;
    check(
        post(
            "watching/imports/20170000-0000-4000-b000-000000000002/match",
            json!({"key":"film","undo":true,"skip":true}),
        ),
        400,
    )
    .await;
    // What cannot be removed says why, on the website and in the phone app.
    for (id, web_text, code) in [
        (
            5,
            "This import is finished, so it can't be removed.",
            "import_started",
        ),
        (6, "An import is still running.", "import_running"),
    ] {
        let id = format!("20170000-0000-4000-b000-00000000000{id}");
        let path = format!("watching/imports/{id}");
        let reply: Value = check(web(Method::DELETE, &path), 409)
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(reply["error"], web_text);
        let reply: Value = check(
            client
                .delete(format!("{URL}/api/v1/{path}"))
                .bearer_auth(token)
                .header("idempotency-key", uuid::Uuid::new_v4().to_string()),
            409,
        )
        .await
        .json()
        .await
        .unwrap();
        assert_eq!(reply["error"]["code"], code);
    }
    check(
        web(
            Method::DELETE,
            "watching/imports/20170000-0000-4000-b000-000000000007",
        ),
        200,
    )
    .await;
    check(patch(entry, json!({"rating":3.4})), 400).await;
    check(
        patch(entry, json!({"status":"read","expectedVersion":999})),
        409,
    )
    .await;
    let saved:Value=check(patch(entry,json!({"status":"currently_reading","review":"  Hello! ","rating":4.5,"privateNotes":"Private","expectedVersion":1})),200).await.json().await.unwrap();
    assert_eq!(saved["entry"]["review"], "Hello!");
    let session = format!(
        "reading/sessions/{}",
        saved["entry"]["sessions"][0]["id"].as_str().unwrap()
    );
    let progress: Value = check(
        patch(
            &session,
            json!({"progressPercent":43.25,"progressPages":56,"expectedVersion":1}),
        ),
        200,
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(progress["session"]["progressPercent"], 43.25);
    check(
        patch(
            &session,
            json!({"finishedOn":"2026-01-01","startedOn":"2025-12-29"}),
        ),
        200,
    )
    .await;
    check(
        post(
            &format!("{entry}/sessions"),
            json!({"startedOn":"2025-01-01","finishedOn":"2025-01-02"}),
        ),
        201,
    )
    .await;
    check(web(Method::DELETE, &format!("{session}?version=1")), 409).await;
    check(web(Method::DELETE, &session), 200).await;
    check(web(Method::DELETE, entry), 200).await;
    check(web(Method::GET, entry), 404).await;
    let put = |path: &str, d: Value| web(Method::PUT, path).json(&d);
    let title = "20170000-0000-4000-b000-000000000003";
    let show = "20170000-0000-4000-b000-000000000004";
    let movie: Value = check(
        post("watching/entries", json!({"titleId":title,"ignored":1})),
        201,
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(movie["entry"]["status"], "watchlist");
    let film = movie["entry"]["id"].as_str().unwrap();
    let path = format!("watching/entries/{film}");
    let liked: Value = check(
        patch(
            &path,
            json!({"rating":9,"favouritePosition":1,"expectedVersion":1}),
        ),
        200,
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(liked["entry"]["status"], "watched");
    assert_eq!(liked["entry"]["favouritePosition"], 1);
    check(patch(&path, json!({"liked":true,"expectedVersion":1})), 409).await;
    check(
        put(
            "watching/favourites",
            json!({"kind":"movie","entryIds":[film,film]}),
        ),
        400,
    )
    .await;
    check(
        put(
            "watching/favourites",
            json!({"kind":"movie","entryIds":[film]}),
        ),
        200,
    )
    .await;
    // Who sees a new entry, and those that are there only when it is asked for.
    for (who, existing, [public, followers, private]) in [
        ("followers", json!(true), [0, 1, 0]),
        ("public", json!(false), [0, 1, 0]),
        ("private", json!(true), [0, 0, 1]),
    ] {
        let sent = json!({"defaultVisibility":who,"applyToShelf":existing});
        let saved = check(put("watching/sharing", sent), 200).await;
        let saved: Value = saved.json().await.unwrap();
        let counts = json!({"public":public,"followers":followers,"private":private});
        let expected = json!({"sharing":{"defaultVisibility":who,"counts":counts}});
        assert_eq!(saved, expected);
    }
    check(post(&format!("{path}/logs"), json!({"target":"show"})), 400).await;
    let added:Value=check(post("watching/logs",json!({"titleId":title,"externalId":"fixture-1","importSource":"letterboxd","watchedOn":"2025-07-01","review":" A review ","tags":["test"]})),201).await.json().await.unwrap();
    assert_eq!(added["log"]["entryId"], film);
    assert_eq!(added["log"]["review"], "A review");
    let log = added["log"]["id"].as_str().unwrap();
    let updated: Value = check(
        post(
            &format!("{path}/logs"),
            json!({"externalId":"fixture-1","rewatch":true}),
        ),
        201,
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(updated["log"]["id"], log);
    assert_eq!(updated["log"]["review"], "A review");
    let log_path = format!("watching/logs/{log}");
    check(
        patch(&log_path, json!({"expectedVersion":1,"rating":2})),
        409,
    )
    .await;
    check(
        patch(&log_path, json!({"watchedOn":null,"tags":[" First "]})),
        200,
    )
    .await;
    check(web(Method::GET, "watching/diary"), 200).await;
    check(web(Method::DELETE, &log_path), 200).await;
    check(web(Method::DELETE, &path), 200).await;
    let tv: Value = check(
        post(
            "watching/entries",
            json!({"titleId":show,"status":"watching"}),
        ),
        201,
    )
    .await
    .json()
    .await
    .unwrap();
    let series = format!("watching/entries/{}", tv["entry"]["id"].as_str().unwrap());
    let season = format!("{series}/seasons/1/rating");
    let saved: Value = check(put(&season, json!({"rating":7})), 200)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(saved["rating"]["rating"], 7);
    check(
        put(&season, json!({"rating":null,"expectedVersion":1})),
        200,
    )
    .await;
    check(
        post(
            &format!("{series}/episodes"),
            json!({"episodeId":title,"watched":true}),
        ),
        404,
    )
    .await;
    check(
        post(
            &format!("{series}/logs"),
            json!({"target":"season","seasonNumber":1}),
        ),
        201,
    )
    .await;
    check(web(Method::DELETE, &series), 200).await;
}
