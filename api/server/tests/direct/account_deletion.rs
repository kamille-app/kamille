use super::{
    ORIGIN, Server, URL, check,
    direct_sharing::{Person, Way, befriend, body, listed, shared, sign_in, view},
    start,
};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

/// Each deletes a fixture account of its own. What is left of them in the
/// database is checked by `erased.sql`, once the server has stopped.
pub async fn run(
    auth: &PgPool,
    auth_url: &str,
    server: &mut Server,
    owner: &Person<'_>,
    other: &Person<'_>,
) {
    let web = Person::sign_in(owner.client, auth, "leaving-web", 4).await;
    delete(Way::Web, auth, &web, owner, other).await;
    let app = Person::sign_in(owner.client, auth, "leaving-app", 5).await;
    stop_midway(auth, auth_url, server, &app, owner).await;
    delete(Way::App, auth, &app, owner, other).await;
}

/// The server stops in the middle of a deletion. The account can be deleted
/// again once that one is old enough to have ended.
async fn stop_midway(
    auth: &PgPool,
    auth_url: &str,
    server: &mut Server,
    leaving: &Person<'_>,
    owner: &Person<'_>,
) {
    let again = || erase(Way::App, leaving, leaving.id, Some("Café parity 42"));
    let begun = async || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM kamille_auth.erasures WHERE outcome IS NULL",
        )
        .fetch_one(auth)
        .await
        .unwrap()
    };
    assert_eq!(begun().await, 0);
    // Until it stops before the deletion has ended by itself.
    let stopped = async {
        while begun().await == 0 {
            // Only the last step of a deletion locks the administrator.
            let mut held = auth.begin().await.unwrap();
            sqlx::query(r#"SELECT 1 FROM public."user" WHERE id='fixture-sole-admin' FOR UPDATE"#)
                .fetch_one(&mut *held)
                .await
                .unwrap();
            let request = tokio::spawn(again().send());
            while !request.is_finished() && begun().await == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            server.0.kill().unwrap();
            server.0.wait().unwrap();
            let _ = request.await.unwrap();
            held.rollback().await.unwrap();
            // PostgreSQL first has to notice that nobody waits for the last step.
            while sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT FROM pg_stat_activity
                  WHERE datname=current_database() AND application_name='kamille-auth')",
            )
            .fetch_one(auth)
            .await
            .unwrap()
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            *server = start(leaving.client, auth_url, false).await;
        }
    };
    // One round takes seconds. This only ends a test that would never end.
    let limit = Duration::from_secs(300);
    tokio::time::timeout(limit, stopped)
        .await
        .expect("the server did not stop in the middle of a deletion");
    let refused = body(again(), 409).await;
    assert_eq!(refused["error"]["code"], "in_progress");
    let web = erase(Way::Web, leaving, leaving.id, Some("Café parity 42"));
    let web = body(web, 409).await;
    assert_eq!(web["code"], "in_progress");
    assert_eq!(web["error"], refused["error"]["message"]);
    assert_eq!(view(owner, leaving).await, shared(leaving));
    let aged: i64 = sqlx::query_scalar("SELECT sharing_test.age_deletions('11 minutes')")
        .fetch_one(auth)
        .await
        .unwrap();
    assert_eq!(aged, 1);
    // The tries after this count from the start.
    server.0.kill().unwrap();
    server.0.wait().unwrap();
    *server = start(leaving.client, auth_url, false).await;
}

fn erase(way: Way, person: &Person<'_>, name: &str, password: Option<&str>) -> RequestBuilder {
    let (path, field) = match way {
        Way::Web => ("account/delete", "confirmUsername"),
        Way::App => ("settings/account-deletion", "confirmText"),
    };
    // Only the session names the account. Anyone else in the request is ignored.
    let mut sent = json!({"userId":"sharing-owner"});
    sent[field] = json!(name);
    if let Some(password) = password {
        sent["password"] = json!(password);
    }
    person.send(way, Method::POST, path, sent)
}

/// The connector's answer to a list of its tools.
async fn connector(person: &Person<'_>, bearer: &str) -> u16 {
    person
        .client
        .post(format!("{URL}/mcp"))
        .header("accept", "application/json, text/event-stream")
        .bearer_auth(bearer)
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

/// Something of the person's own in the parts of the app that others never see.
async fn keep_a_diary(person: &Person<'_>) {
    let day = "2026-03-02";
    for (path, sent) in [
        (
            "nutrition/entries",
            json!({"id":Uuid::new_v4(),"date":day,"kind":"quick_add","time":"12:30",
                "name":format!("Lunch of {}", person.id),"nutrients":{"caloriesKcal":400}}),
        ),
        (
            "nutrition/water",
            json!({"id":Uuid::new_v4(),"date":day,"time":"13:00","volumeMl":250}),
        ),
        (
            "fitness/body-check-ins",
            json!({"id":Uuid::new_v4(),"date":day,
                "measurements":[{"name":"Weight","kind":"weight","unit":"kg","value":70}]}),
        ),
    ] {
        check(person.send(Way::App, Method::POST, path, sent), 201).await;
    }
    let film = json!({"titleId":"b0000000-0000-4000-8000-000000000003"});
    let entries = "watching/entries";
    check(person.send(Way::Web, Method::POST, entries, film), 201).await;
}

async fn delete(
    way: Way,
    auth: &PgPool,
    leaving: &Person<'_>,
    owner: &Person<'_>,
    other: &Person<'_>,
) {
    let workout = format!("posts/workout:{}", owner.workout(1));
    let book = format!("posts/{}", owner.book(1));
    let counts = async || {
        let mut seen = vec![];
        for path in [&workout, &book] {
            let post = body(owner.get(Way::App, path), 200).await;
            let comments = body(owner.get(Way::App, &format!("{path}/comments")), 200).await;
            seen.push(json!([
                post["likeCount"],
                post["commentCount"],
                comments["items"]
            ]));
        }
        seen
    };
    let before = counts().await;
    let friends = body(owner.get(Way::App, "profiles/me"), 200).await["friendCount"].clone();
    assert_eq!(view(owner, leaving).await, shared(leaving));

    // Traces with other people: comments and likes both ways, and a request.
    for path in [&workout, &book] {
        let comment = json!({"id":Uuid::new_v4(),"body":format!("Comment of {}", leaving.id)});
        let comments = format!("{path}/comments");
        check(
            leaving.send(Way::App, Method::POST, &comments, comment),
            201,
        )
        .await;
        let like = format!("{path}/like");
        check(leaving.send(Way::App, Method::PUT, &like, Value::Null), 200).await;
    }
    for path in [
        format!("posts/workout:{}", leaving.workout(1)),
        format!("posts/{}", leaving.book(1)),
    ] {
        let id = Uuid::new_v4();
        let comment = json!({"id":id,"body":"Comment of the owner"});
        let comments = format!("{path}/comments");
        check(owner.send(Way::App, Method::POST, &comments, comment), 201).await;
        let like = format!("{comments}/{id}/like");
        check(leaving.send(Way::App, Method::PUT, &like, Value::Null), 200).await;
    }
    befriend(way, leaving, "ask", other.id, Ok("request_sent")).await;
    assert_eq!(
        listed(other, "friend-requests?direction=received").await,
        [leaving.id]
    );
    assert_ne!(counts().await, before);
    let label = json!({"label":format!("Connector of {}", leaving.id)});
    let minted = body(
        leaving.send(Way::Web, Method::POST, "muse/token", label),
        201,
    )
    .await;
    let bearer = minted["token"].as_str().unwrap();
    assert_eq!(connector(leaving, bearer).await, 200);
    keep_a_diary(leaving).await;
    // The search after the deletion proves nothing about a table without a row.
    // A new table with an account in it needs one too, here or in `sharing.sql`.
    let empty: Vec<String> = sqlx::query_scalar("SELECT * FROM sharing_test.tables_without($1)")
        .bind(leaving.id)
        .fetch_all(auth)
        .await
        .unwrap();
    assert_eq!(empty, Vec::<String>::new());

    // Nothing happens without the name and the password.
    let password = "Café parity 42";
    let refusals = match way {
        Way::Web => [
            (400, "confirm_mismatch"),
            (400, "password_required"),
            (403, "wrong_password"),
        ],
        Way::App => [
            (422, "invalid_request"),
            (422, "invalid_request"),
            (403, "wrong_password"),
        ],
    };
    for ((status, code), request) in refusals.into_iter().zip([
        erase(way, leaving, owner.id, Some(password)),
        erase(way, leaving, leaving.id, None),
        erase(way, leaving, leaving.id, Some("incorrect")),
    ]) {
        let refused = body(request, status).await;
        let given = match way {
            Way::Web => &refused["code"],
            Way::App => &refused["error"]["code"],
        };
        assert_eq!(*given, code);
    }
    assert_eq!(view(owner, leaving).await, shared(leaving));

    // The deletion waits too long: before it begins for the account itself, and
    // after that for the administrator, whom only its last step locks.
    let (locked, again, text) = match way {
        Way::Web => (leaving.id, true, "Nothing was wrong"),
        Way::App => ("fixture-sole-admin", false, "may already be disconnected"),
    };
    let mut held = auth.begin().await.unwrap();
    sqlx::query(r#"SELECT 1 FROM public."user" WHERE id=$1 FOR UPDATE"#)
        .bind(locked)
        .fetch_one(&mut *held)
        .await
        .unwrap();
    let request = erase(way, leaving, leaving.id, Some(password));
    let waited = check(request, 503).await;
    held.rollback().await.unwrap();
    assert_eq!(waited.headers().contains_key("retry-after"), again);
    assert!(waited.text().await.unwrap().contains(text));
    assert_eq!(view(owner, leaving).await, shared(leaving));

    let name = format!(" @{} ", leaving.id.to_uppercase());
    let request = erase(way, leaving, &name, Some(password));
    match way {
        Way::Web => {
            let done = check(request, 200).await;
            let cookie = done.headers()["set-cookie"].to_str().unwrap();
            assert!(cookie.contains("session_token=;") && cookie.contains("Max-Age=0"));
            assert_eq!(done.json::<Value>().await.unwrap(), json!({"deleted":true}));
        }
        Way::App => {
            let done = check(request, 204).await;
            assert!(!done.headers().contains_key("set-cookie"));
        }
    }

    // Every way in is closed, also the ones that did not ask for it.
    check(leaving.get(Way::Web, "account/delete"), 401).await;
    check(leaving.get(Way::App, "settings/account-deletion"), 401).await;
    check(erase(way, leaving, &name, Some(password)), 401).await;
    assert_eq!(connector(leaving, bearer).await, 401);
    for way in [Way::Web, Way::App] {
        check(sign_in(leaving.client, auth, leaving.id, way).await, 401).await;
    }

    // To everyone else the account is one that never was.
    let gone = json!({
        "app": {
            "profile": 404, "relationship": null, "canViewPosts": null, "posts": [404, []],
            "feed": [], "single": [404, 404, 404, 404, 404, 404],
            "comments": [404, 404, 404, 404, 404, 404], "friends": [404, false],
        },
        "web": {
            "profile": 404, "relationship": null, "canViewPosts": null, "posts": null,
            "feed": [[], []],
            "comments": [404, 404, 404, 404, 404, 404], "friends": [404, false],
        },
        "shared": [false, false, false], "hidden": [false, false, false],
    });
    for person in [owner, other] {
        assert_eq!(view(person, leaving).await, gone);
        for way in [Way::Web, Way::App] {
            befriend(way, person, "ask", leaving.id, Err(404)).await;
        }
        let notices = body(person.get(Way::App, "notifications"), 200).await;
        assert!(!notices.to_string().contains(leaving.id), "{notices}");
        let found = body(
            person.get(Way::App, &format!("people?q={}", leaving.id)),
            200,
        )
        .await;
        assert!(!found.to_string().contains(leaving.id), "{found}");
    }
    // What the owner was told stays, without saying who it was.
    let notices = body(owner.get(Way::App, "notifications"), 200).await;
    assert!(notices["items"].as_array().unwrap().iter().any(|row| {
        row["actor"].is_null() && row["title"] == "Someone accepted your friend request"
    }));
    assert_eq!(counts().await, before);
    assert!(
        !listed(owner, "friends")
            .await
            .contains(&leaving.id.to_owned())
    );
    assert!(
        listed(other, "friend-requests?direction=received")
            .await
            .is_empty()
    );
    let left = body(owner.get(Way::App, "profiles/me"), 200).await["friendCount"].clone();
    assert_eq!(left.as_i64().unwrap(), friends.as_i64().unwrap() - 1);
    let guest = owner
        .client
        .get(format!("{URL}/api/social/profile/{}", leaving.id))
        .header("origin", ORIGIN);
    check(guest, 404).await;
}
