use super::{ORIGIN, URL, check};
use reqwest::Client;
use serde_json::{Value, json};
use url::Url;

pub async fn run(client: &Client, cookie: &str) {
    let web = |method, path: &str| {
        client
            .request(method, format!("{URL}/api/{path}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    let get = |path: &str| web(reqwest::Method::GET, path);
    let post = |path: &str| web(reqwest::Method::POST, path);
    let delete = |path: &str| web(reqwest::Method::DELETE, path);
    for path in [
        "accounts",
        "providers",
        "github/activity",
        "github/available",
        "sync-history",
    ] {
        check(get(&format!("integrations/{path}")), 200).await;
    }
    check(get("integrations/sync-history?limit=0"), 400).await;
    check(post("integrations/google-calendar/sync"), 404).await;
    check(post("integrations/whoop/sync"), 400).await;
    check(post("integrations/hardcover/sync"), 202).await;
    check(post("integrations/hardcover/sync"), 429).await;
    check(post("integrations/connect/hardcover"), 501).await;
    check(post("integrations/connect/fake"), 404).await;
    check(
        post("integrations/settings/hardcover").json(&json!({})),
        400,
    )
    .await;
    check(
        post("integrations/github/sharing").json(&json!({"enabled":true})),
        400,
    )
    .await;
    check(
        post("integrations/hevy/connect").json(&json!({"apiKey":" "})),
        400,
    )
    .await;
    check(
        post("integrations/spotify/feed").json(&json!({"enabled":"no"})),
        400,
    )
    .await;
    check(get("integrations/google-calendar/connect"), 404).await;
    for slug in ["hardcover", "spotify", "strava", "whoop"] {
        let connect = || get(&format!("integrations/{slug}/connect"));
        let linked = check(connect().header("sec-fetch-site", "cross-site"), 302).await;
        assert_eq!(
            linked.headers()["location"],
            format!("/dashboard/integrations#{slug}")
        );
        assert!(!linked.headers().contains_key("set-cookie"));
        for site in ["same-origin", "same-site", "none"] {
            let start = check(connect().header("sec-fetch-site", site), 302).await;
            assert!(start.headers().contains_key("set-cookie"));
        }
        let start = check(connect(), 302).await;
        let url = Url::parse(start.headers()["location"].to_str().unwrap()).unwrap();
        let state = url
            .query_pairs()
            .find(|(k, _)| k == "state")
            .unwrap()
            .1
            .into_owned();
        assert!(!url.as_str().contains("synthetic-secret"));
        if slug == "whoop" {
            assert_eq!(state.len(), 8);
        }
        if slug == "hardcover" {
            assert!(url.as_str().contains("code_challenge_method=S256"));
        }
        let mut cookies = cookie.to_string();
        for h in start.headers().get_all("set-cookie") {
            let c = h.to_str().unwrap();
            assert!(c.contains("HttpOnly") && c.contains("Secure"));
            cookies.push_str("; ");
            cookies.push_str(c.split(';').next().unwrap());
        }
        let base = format!("{URL}/api/integrations/{slug}/callback");
        // The person left out their private activities on Strava's page.
        if slug == "strava" {
            let query = format!("state={state}&code=unused&scope=read,activity:read");
            let refused = client.get(format!("{base}?{query}"));
            let refused = check(refused.header("cookie", &cookies), 302).await;
            assert_eq!(
                refused.headers()["location"],
                "/dashboard/integrations?error=strava-scopes"
            );
            continue;
        }
        let callback = |query: &str| {
            client
                .get(format!("{base}?{query}"))
                .header("cookie", &cookies)
        };
        for query in [
            "state=wrong&code=ignored".to_string(),
            format!("state={state}&error=access_denied"),
            format!("state={state}&code=replay&iss=https%3A%2F%2Fapi.hardcover.app"),
        ] {
            let denied = check(callback(&query), 302).await;
            assert_eq!(
                denied.headers()["location"],
                format!("/dashboard/integrations?error={slug}")
            );
            assert!(
                denied.headers()["set-cookie"]
                    .to_str()
                    .unwrap()
                    .contains("Max-Age=0")
            );
        }
    }
    check(get("account/storage"), 200).await;
    check(get("profile/get-picture"), 200).await;
    let status = check(get("account/delete"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(status["proof"], "password");
    assert_eq!(status["confirmText"], "auth-parity@example.test");
    assert_eq!(status["recentSignIn"], true);
    let mint = check(post("muse/token").json(&json!({"label":" Test app "})), 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let token = mint["token"].as_str().unwrap();
    assert!(token.starts_with("kml_muse_"));
    let listing = check(get("muse/token"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(listing["tokens"][0]["label"], "Test app");
    assert!(!listing.to_string().contains(token));
    let discovery = client
        .get(format!("{URL}/.well-known/oauth-protected-resource/mcp"))
        .send()
        .await
        .unwrap();
    assert_eq!(discovery.status(), 200);
    assert_eq!(discovery.headers()["cache-control"], "public, max-age=3600");
    assert_eq!(
        discovery.json::<Value>().await.unwrap()["resource"],
        "https://kamille.app/mcp"
    );
    let list = || {
        client
            .post(format!("{URL}/mcp"))
            .header("cookie", cookie)
            .header("accept", "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}))
    };
    assert_eq!(list().send().await.unwrap().status(), 401);
    let tools = list().bearer_auth(token).send().await.unwrap();
    assert_eq!(tools.status(), 200);
    let catalog: Value =
        serde_json::from_str(include_str!("../../src/public/mcp/catalog.json")).unwrap();
    assert_eq!(
        tools.json::<Value>().await.unwrap()["result"]["tools"],
        catalog["tools"]
    );
    let rpc = |bearer: &str, body: Value| {
        client
            .post(format!("{URL}/mcp"))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(bearer)
            .json(&body)
    };
    let who = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"whoami","arguments":{"userId":"auth-linked"}}});
    let identity = rpc(token, who.clone())
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let text = identity["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Auth Parity"));
    assert!(!text.contains("@example") && !text.contains("auth-linked"));
    let bad_batch = rpc(
        token,
        json!([who,{"jsonrpc":"2.0","id":3,"method":"ping","params":42}]),
    )
    .send()
    .await
    .unwrap();
    assert_eq!(bad_batch.status(), 400);
    assert_eq!(
        bad_batch.json::<Value>().await.unwrap()["error"]["code"],
        -32700
    );
    let mut first = Value::Null;
    for i in 0..2 {
        let revoked = check(delete("muse/token").json(&json!({"id":mint["id"]})), 200)
            .await
            .json::<Value>()
            .await
            .unwrap();
        if i == 0 {
            first = revoked;
        } else {
            assert_eq!(first, revoked);
        }
    }
    check(delete("oauth/grants").json(&json!({"id":mint["id"]})), 404).await;

    let mut input = json!({"client_id":"direct-fixture","state":"abc&123","redirect_uri":"https://client.example.test/return?app=yes","code_challenge":"b".repeat(43),"code_challenge_method":"S256","response_type":"code","scope":"read"});
    let revoked = list().bearer_auth(token).send().await.unwrap();
    assert_eq!(revoked.status(), 401);
    assert!(
        revoked.headers()["www-authenticate"]
            .to_str()
            .unwrap()
            .contains("invalid_token")
    );
    let auth = client
        .get(format!("{URL}/oauth/authorize"))
        .query(&input)
        .send()
        .await
        .unwrap();
    assert_eq!(auth.status(), 302);
    assert!(
        auth.headers()["location"]
            .to_str()
            .unwrap()
            .starts_with("/oauth/consent?")
    );
    let path = "oauth/consent";
    for name in [
        "client_id",
        "redirect_uri",
        "scope",
        "state",
        "code_challenge",
    ] {
        let twice = [(name, input[name].as_str().unwrap())];
        let page = client
            .get(format!("{URL}/oauth/authorize"))
            .query(&input)
            .query(&twice)
            .send()
            .await
            .unwrap();
        assert_eq!(page.status(), 400, "{name}");
        assert!(!page.headers().contains_key("location"));
        let refused = check(get(path).query(&input).query(&twice), 400)
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(
            refused,
            json!({"error":"The app asked in a way Kamille doesn't support: each parameter may appear only once."})
        );
    }
    let guest = check(client.get(format!("{URL}/api/{path}")).query(&input), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert!(guest["user"].is_null() && guest["access"].is_null());
    let details = check(get(path).query(&input), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(details["client"]["redirectHost"], "client.example.test");
    assert_eq!(details["user"]["email"], "auth-parity@example.test");
    assert_eq!(details["request"], input);
    assert!(
        details["access"]["read"]
            .as_str()
            .unwrap()
            .contains("bowel movements")
    );
    let denied = check(post(path).json(&details["request"]), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert!(
        denied["redirectTo"]
            .as_str()
            .unwrap()
            .contains("error=access_denied")
    );
    input["approve"] = json!(true);
    input["grantedScope"] = json!("read write");
    input["redirect_uri"] = json!("https://other.example.test/");
    check(post(path).json(&input), 400).await;
    input["redirect_uri"] = json!("http://127.0.0.1:45111/return");
    let granted = check(post(path).json(&input), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let redirect = Url::parse(granted["redirectTo"].as_str().unwrap()).unwrap();
    let query = redirect
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(redirect.port(), Some(45111));
    assert!(query["code"].starts_with("kml_oac_"));
    assert_eq!(query["state"], "abc&123");
    assert_eq!(query["iss"], ORIGIN);
    async fn oauth(request: reqwest::RequestBuilder, status: u16) -> reqwest::Response {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), status, "{}", response.url().path());
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["access-control-allow-origin"], "*");
        response
    }
    let registration = client
        .post(format!("{URL}/oauth/register"))
        .json(&json!({"client_name":"A “Reader”","redirect_uris":["cursor://callback"]}));
    let app = oauth(registration, 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(app["client_name"], "A Reader");
    let client_id = app["client_id"].as_str().unwrap();
    let basic = || {
        client
            .post(format!("{URL}/oauth/token"))
            .basic_auth(client_id, app["client_secret"].as_str())
    };
    let denial = oauth(
        client
            .post(format!("{URL}/oauth/token"))
            .json(&json!({"client_id":client_id,"client_secret":"incorrect"})),
        401,
    )
    .await;
    assert_eq!(
        denial.headers()["www-authenticate"],
        "Basic realm=\"kamille\""
    );
    oauth(basic().json(&json!({"client_id":"direct-fixture"})), 401).await;
    let verifier = "x".repeat(64);
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    input["code_challenge"] = json!(URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())));
    input["redirect_uri"] = json!("cursor://callback");
    input["client_id"] = json!(client_id);
    // With one registered address the client may leave it out. The answer
    // names it, and is all that the decision needs.
    let mut short = input.clone();
    for name in ["redirect_uri", "approve", "grantedScope"] {
        short.as_object_mut().unwrap().remove(name);
    }
    let mut decision = check(get(path).query(&short), 200)
        .await
        .json::<Value>()
        .await
        .unwrap()["request"]
        .take();
    short["redirect_uri"] = json!("cursor://callback");
    assert_eq!(decision, short);
    decision["approve"] = json!(true);
    decision["grantedScope"] = json!("read write");
    assert_eq!(decision, input);
    let grant = || post(path).json(&decision);
    let redeem = |code: &str, v: &str| {
        basic().json(&json!({"grant_type":"authorization_code","code":code,"code_verifier":v,"redirect_uri":"cursor://callback"}))
    };
    let rotate = |token: &Value, scope: &str| {
        basic().json(&json!({"grant_type":"refresh_token","refresh_token":token,"scope":scope}))
    };
    for attempt in 0..4 {
        let result = check(grant(), 200).await.json::<Value>().await.unwrap();
        let url = Url::parse(result["redirectTo"].as_str().unwrap()).unwrap();
        let code = url.query_pairs().find(|p| p.0 == "code").unwrap().1;
        if attempt == 0 {
            oauth(redeem(&code, &"y".repeat(64)), 400).await;
            oauth(redeem(&code, &verifier), 400).await;
            continue;
        }
        let issued = oauth(redeem(&code, &verifier), 200)
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(issued["scope"], "read");
        if attempt == 1 {
            // A read-only grant must not discover or dispatch write tools.
            let bearer = issued["access_token"].as_str().unwrap();
            let expected: Vec<_> = catalog["tools"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|t| t["annotations"]["readOnlyHint"] == true)
                .collect();
            let visible = list()
                .bearer_auth(bearer)
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap();
            assert_eq!(visible["result"]["tools"], json!(expected));
            let refused=rpc(bearer,json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"add_task","arguments":{}}})).send().await.unwrap().json::<Value>().await.unwrap();
            assert_eq!(refused["error"]["code"], -32602);
            assert_eq!(refused["error"]["message"], "Tool not found");
        }
        let old = &issued["refresh_token"];
        if attempt == 1 {
            oauth(redeem(&code, &verifier), 400).await;
            oauth(rotate(old, ""), 400).await;
            continue;
        }
        oauth(rotate(old, "write"), 400).await;
        let (a, b) = tokio::join!(
            oauth(rotate(old, "read"), 200),
            oauth(rotate(old, "read"), 200)
        );
        let a = a.json::<Value>().await.unwrap();
        let b = b.json::<Value>().await.unwrap();
        assert_eq!(a["refresh_token"], b["refresh_token"]);
        assert_ne!(a["access_token"], b["access_token"]);
        let second = oauth(rotate(&a["refresh_token"], ""), 200)
            .await
            .json::<Value>()
            .await
            .unwrap();
        if attempt == 2 {
            oauth(rotate(old, ""), 400).await;
        } else {
            oauth(
                client
                    .post(format!("{URL}/oauth/revoke"))
                    .basic_auth(client_id, app["client_secret"].as_str())
                    .json(&json!({"token":second["refresh_token"]})),
                200,
            )
            .await;
        }
        oauth(rotate(&second["refresh_token"], ""), 400).await;
        assert_eq!(
            list()
                .bearer_auth(second["access_token"].as_str().unwrap())
                .send()
                .await
                .unwrap()
                .status(),
            401
        );
    }
    input["code_challenge_method"] = json!("plain");
    check(post(path).json(&input), 400).await;
}

pub async fn calendar(client: &Client, cookie: &str, linked: &str) {
    let window = "/api/calendar/events?from=2026-03-08&to=2026-03-08&tz=America%2FNew_York";
    let read = |cookie: &str| {
        client
            .get(format!("{URL}{window}"))
            .header("cookie", cookie)
    };
    check(read(cookie), 404).await;
    let events = check(read(linked), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert!(!events.to_string().contains("unexposed"));
    assert_eq!(events["events"].as_array().unwrap().len(), 2);
    assert_eq!(events["events"][0]["lastDay"], "2026-03-09");
    assert_eq!(events["events"][1]["startsAt"], "2026-03-08T05:00:00.000Z");
    let endpoint = format!("{URL}/api/integrations/google-calendar/calendars");
    let saved = check(
        client
            .put(endpoint)
            .header("origin", ORIGIN)
            .header("cookie", linked)
            .json(&json!({"calendarIds":[]})),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(saved["calendars"][0]["selected"], false);
    let now = check(read(linked), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(now["events"], json!([]));
}

pub async fn hooks(client: &Client) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use ring::hmac;
    let callback = format!("{URL}/api/integrations/strava/webhook/callback");
    let url = format!("{callback}?hub.mode=subscribe&hub.challenge=fixture&hub.verify_token=");
    check(client.get(format!("{url}wrong")), 403).await;
    let reply = check(client.get(format!("{url}synthetic-verify")), 200).await;
    assert_eq!(
        reply.json::<Value>().await.unwrap(),
        json!({"hub.challenge":"fixture"})
    );
    check(client.post(&callback).json(&json!({})), 400).await;
    check(client.post(&callback).json(&json!({"subscription_id":1234,"event_time":1,"object_id":123,"owner_id":123,"object_type":"athlete","aspect_type":"update","updates":{"authorized":false}})),200).await;
    let todoist = format!("{URL}/api/integrations/todoist/webhook");
    let raw = r#"{"user_id":"synthetic-todoist","event_name":"item:updated"}"#;
    let key = hmac::Key::new(hmac::HMAC_SHA256, b"synthetic-hook");
    let sig = STANDARD.encode(hmac::sign(&key, raw.as_bytes()));
    let signed = || client.post(&todoist).header("x-todoist-hmac-sha256", &sig);
    check(signed().body(format!("{raw} ")), 401).await;
    check(signed().body(raw), 200).await;
    check(
        client.post(format!("{URL}/api/internal/summary-emails")),
        503,
    )
    .await;
    check(client.get(format!("{URL}/api/notifications/fixture")), 404).await;
}
