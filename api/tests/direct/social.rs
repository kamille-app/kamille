use super::{ORIGIN, URL, check};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};

async fn body(req: RequestBuilder, status: u16) -> Value {
    let res = check(req, status).await;
    assert!(res.headers().get("x-kamille-write").is_none());
    res.json().await.unwrap()
}

pub async fn run(client: &Client, cookie: &str, login: &str) {
    let web = |method: Method, path: &str| {
        client
            .request(method, format!("{URL}/api/{path}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    let get = |path: &str| web(Method::GET, path);
    let post = |path: &str| web(Method::POST, path);
    let delete = |path: &str| web(Method::DELETE, path);
    for path in [
        "social/search?q=test",
        "social/friends",
        "social/blocks",
        "social/friend-requests",
    ] {
        check(get(path), 200).await;
    }
    let profile = "social/profile/auth-linked";
    let anonymous = body(client.get(format!("{URL}/api/{profile}")), 200).await;
    assert_eq!(
        anonymous["viewerState"],
        json!({"relationship":null,"canViewActivities":false,"isOwner":false})
    );
    assert!(anonymous.get("activities").is_none());
    assert_eq!(
        body(get(profile), 200).await["viewerState"]["relationship"],
        "none"
    );
    check(get("social/profile/Auth-Linked"), 404).await;
    check(get("profile/address?id=auth-linked"), 404).await;
    check(get("profile/address?id=auth-parity"), 200).await;
    let target = json!({"userId":"auth-linked","action":"accept","actorId":"auth-provider"});
    check(
        post("social/friends").json(&json!({"userId":"auth-parity"})),
        400,
    )
    .await;
    check(post("social/friends").json(&json!({"data":target})), 400).await;
    let requested = body(post("social/friends").json(&target), 200).await;
    assert_eq!(requested, json!({"relationship":"requested"}));
    let list = body(get("social/friend-requests"), 200).await;
    assert_eq!(list["outgoing"][0]["userId"], "auth-linked");
    check(post("social/friend-requests/accept").json(&target), 404).await;
    check(post("social/friend-requests/cancel").json(&target), 200).await;
    check(post("social/blocks").json(&target), 200).await;
    check(post("social/friends").json(&target), 404).await;
    check(get(profile), 404).await;
    assert_eq!(
        body(get("social/blocks"), 200).await["people"][0]["userId"],
        "auth-linked"
    );
    check(delete("social/blocks").json(&target), 200).await;
    check(
        post("activities/create").json(&json!({"sport":"bogus"})),
        400,
    )
    .await;
    let entry=body(post("activities/create").json(&json!({"sport":"walk","title":"  Direct walk ","startTime":"2025-03-02T03:04:00Z","durationSec":500,"userId":"auth-linked"})),201).await;
    assert_eq!(entry["userId"], "auth-parity");
    assert_eq!(entry["title"], "Direct walk");
    assert_eq!(entry["visibility"], "followers");
    let id = entry["id"].as_str().unwrap();
    let replay=body(post("activities/create").json(&json!({"id":id,"sport":"walk","title":"Direct walk","startTime":"2025-03-02T03:04:00Z","durationSec":500})),201).await;
    assert_eq!(replay, entry);
    check(
        post("activities/create").json(&json!({"id":id,"sport":"ride"})),
        409,
    )
    .await;
    check(get("feed?cursor=invalid"), 400).await;
    let feed = body(get("feed?tz=Europe%2FLondon"), 200).await;
    assert!(
        feed["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == id && row["userId"] == "auth-parity")
    );
    assert!(feed["updates"].is_array());
    let report = |target: Value, block: bool| {
        post("social/reports").json(&json!({"target":target,"reason":"spam","note":"  Synthetic only  ","alsoBlock":block,"snapshot":{"displayName":"fake"}}))
    };
    check(
        report(
            json!({"type":"post","postId":format!("workout:{id}")}),
            false,
        ),
        400,
    )
    .await;
    check(
        report(json!({"type":"person","userId":"missing"}), false),
        404,
    )
    .await;
    let person = json!({"type":"person","userId":"auth-linked"});
    for already in [false, true] {
        assert_eq!(
            body(report(person.clone(), true), 200).await,
            json!({"alreadyReported":already})
        );
    }
    check(get(profile), 404).await;
    check(delete("social/blocks").json(&target), 200).await;
    let likes = format!("activities/{id}/likes");
    for _ in 0..2 {
        assert_eq!(
            body(post(&likes), 200).await,
            json!({"liked":true,"likesCount":1})
        );
    }
    assert_eq!(
        body(delete(&likes), 200).await,
        json!({"liked":false,"likesCount":0})
    );
    let comments = format!("activities/{id}/comments");
    check(post(&comments).json(&json!({"body":""})), 400).await;
    let comment = body(
        post(&comments).json(&json!({"body":"Hello","commentId":"forged"})),
        200,
    )
    .await;
    assert_eq!(comment["commentsCount"], 1);
    assert_eq!(comment["comment"]["body"], "Hello");
    assert!(comment.get("ownerId").is_none());
    let comment_id = comment["comment"]["id"].as_str().unwrap();
    let comment_likes = format!("comments/{comment_id}/likes");
    check(post(&comment_likes), 200).await;
    assert_eq!(
        body(get(&comments), 200).await["comments"][0]["likesCount"],
        1
    );
    check(delete(&comment_likes), 200).await;
    let comment_path = format!("{comments}/{comment_id}");
    assert_eq!(
        body(delete(&comment_path), 200).await,
        json!({"commentsCount":0})
    );
    check(delete(&comment_path), 404).await;
    check(get("feed/updates/no/comments"), 404).await;
    let linked = |method: Method, path: &str| {
        client
            .request(method, format!("{URL}/api/{path}"))
            .header("cookie", login)
            .header("origin", ORIGIN)
    };
    let own = body(linked(Method::GET, profile), 200).await;
    assert_eq!(own["github"]["last30Days"]["commits"], 9);
    check(
        linked(Method::GET, "social/profile/auth-linked?cursor=invalid"),
        400,
    )
    .await;
    let timeline = body(linked(Method::GET, "feed"), 200).await;
    let update = &timeline["updates"][0];
    assert_eq!(update["type"], "github");
    assert_eq!(update["counts"]["commits"], 9);
    assert!(!update.to_string().contains("private-repo-id"));
    let path = format!("feed/updates/{}", update["id"].as_str().unwrap());
    let replies = format!("{path}/comments");
    check(get(&replies), 404).await;
    check(post(&format!("{path}/likes")), 404).await;
    let row = body(
        linked(Method::POST, &replies).json(&json!({"body":"provider reply"})),
        200,
    )
    .await;
    let reply = row["comment"]["id"].as_str().unwrap();
    let likes = format!("feed/update-comments/{reply}/likes");
    check(linked(Method::POST, &likes), 200).await;
    assert_eq!(
        body(linked(Method::GET, &replies), 200).await["comments"][0]["likesCount"],
        1
    );
    check(linked(Method::DELETE, &likes), 200).await;
    check(linked(Method::DELETE, &format!("{replies}/{reply}")), 200).await;
}
