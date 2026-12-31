use super::{
    check,
    direct_sharing::{Person, Way, body},
};
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

const LIST: &str = "d1000000-0000-4000-8000-000000000002";
const SECTION: &str = "d1000000-0000-4000-8000-000000000003";
const THEIRS: &str = "d3000000-0000-4000-8000-000000000004";

/// Reopening and reordering tasks on the app's routes.
pub async fn run(owner: &Person<'_>, other: &Person<'_>) {
    reopen(owner, other).await;
    reorder(owner, other).await;
}

async fn add(owner: &Person<'_>, title: &str, place: Value) -> String {
    let id = Uuid::new_v4().to_string();
    let mut sent = json!({"id":id,"title":title,"projectId":LIST});
    sent.as_object_mut()
        .unwrap()
        .extend(place.as_object().unwrap().clone());
    let task = body(owner.send(Way::App, Method::POST, "tasks", sent), 201).await;
    assert_eq!(task["id"], json!(id));
    id
}

async fn task(owner: &Person<'_>, id: &str) -> Value {
    body(owner.get(Way::App, &format!("tasks/{id}")), 200).await["task"].take()
}

async fn reopen(owner: &Person<'_>, other: &Person<'_>) {
    let parent = add(owner, "Parent", json!({})).await;
    let child = add(owner, "Child", json!({"parentId":parent})).await;
    let sibling = add(owner, "Sibling", json!({"parentId":parent})).await;
    let change = |person: &Person<'_>, act: &str, id: &str, version: &Value| {
        let sent = json!({"version":version});
        person.send(Way::App, Method::POST, &format!("tasks/{id}/{act}"), sent)
    };
    let done = async || {
        let mut done = vec![];
        for id in [&parent, &child, &sibling] {
            done.push(task(owner, id).await["isCompleted"] == true);
        }
        done
    };
    let version = task(owner, &parent).await["version"].clone();
    check(change(owner, "complete", &parent, &version), 200).await;
    assert_eq!(done().await, [true, true, true]);

    // Not by anyone else, nor by a device that has not seen the last change.
    let version = task(owner, &child).await["version"].clone();
    check(change(other, "reopen", &child, &version), 404).await;
    let behind = json!(version.as_i64().unwrap() - 1);
    let refused = body(change(owner, "reopen", &child, &behind), 409).await;
    assert_eq!(refused["error"]["code"], "version_conflict");
    assert_eq!(refused["error"]["current"]["id"], json!(child));
    check(change(owner, "reopen", &child, &Value::Null), 422).await;
    assert_eq!(done().await, [true, true, true]);

    // The parents above it open too, the other subtasks stay completed.
    let key = Uuid::new_v4().to_string();
    let request = || {
        let mut request = change(owner, "reopen", &child, &version).build().unwrap();
        request
            .headers_mut()
            .insert("idempotency-key", key.parse().unwrap());
        owner.client.execute(request)
    };
    let first = request().await.unwrap();
    assert_eq!(first.status(), 200);
    assert!(!first.headers().contains_key("idempotency-replayed"));
    let opened: Value = first.json().await.unwrap();
    assert_eq!(opened["isCompleted"], false);
    assert_eq!(opened, task(owner, &child).await);
    assert_eq!(done().await, [false, false, true]);
    let again = request().await.unwrap();
    assert_eq!(again.status(), 200);
    assert_eq!(again.headers()["idempotency-replayed"], "true");
    assert_eq!(again.json::<Value>().await.unwrap(), opened);
    // An open task is answered as it is.
    let same = body(change(owner, "reopen", &child, &opened["version"]), 200).await;
    assert_eq!(same, opened);
    assert_eq!(done().await, [false, false, true]);
}

async fn reorder(owner: &Person<'_>, other: &Person<'_>) {
    let place = json!({"sectionId":SECTION});
    let mut ids = vec![];
    for title in ["A", "B", "C", "D"] {
        ids.push(add(owner, title, place.clone()).await);
    }
    let elsewhere = add(owner, "Elsewhere", json!({})).await;
    let [a, b, c, d] = ids.as_slice() else {
        unreachable!()
    };
    let sort = |person: &Person<'_>, ids: Value| {
        person.send(
            Way::App,
            Method::POST,
            "tasks/reorder",
            json!({"taskIds":ids}),
        )
    };
    let order = async || {
        let mut rows = vec![];
        for id in &ids {
            let row = task(owner, id).await;
            rows.push((row["order"].as_i64().unwrap(), row["title"].clone()));
        }
        rows.sort_by_key(|row| row.0);
        rows.into_iter()
            .map(|row| row.1.as_str().unwrap().to_owned())
            .collect::<String>()
    };
    assert_eq!(order().await, "ABCD");
    // Siblings that were left out come after, in the order they had.
    let version = task(owner, a).await["version"].as_i64().unwrap();
    let moved = body(sort(owner, json!([d, b])), 200).await;
    assert_eq!(order().await, "DBAC");
    let changed: Vec<_> = moved["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["title"].as_str().unwrap())
        .collect();
    assert_eq!(changed, ["D", "A", "C"], "B kept its place");
    assert_eq!(moved["tasks"][1], task(owner, a).await);
    assert_eq!(moved["tasks"][1]["version"], version + 1);
    let same = body(sort(owner, json!([d, b])), 200).await;
    assert_eq!(same, json!({"tasks":[]}));

    // One task that does not belong stops the whole change.
    for (list, status, code) in [
        (json!([c, elsewhere]), 409, "not_allowed"),
        (json!([c, THEIRS]), 404, "not_found"),
        (json!([c, Uuid::new_v4()]), 404, "not_found"),
        (json!([]), 422, "invalid_request"),
        (json!([c, "x"]), 422, "invalid_request"),
    ] {
        let refused = body(sort(owner, list), status).await;
        assert_eq!(refused["error"]["code"], code);
    }
    check(sort(other, json!([c, a])), 404).await;
    assert_eq!(order().await, "DBAC");
    assert_eq!(
        body(sort(owner, json!([c, a, b, d])), 200).await["tasks"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(order().await, "CABD");
}
