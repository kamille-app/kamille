use super::{ORIGIN, URL, check};
use chrono::{TimeDelta, Utc};
use reqwest::{Client, Method};
use serde_json::{Value, json};

/// Overdue repeating tasks, completed one at a time and together.
pub async fn run(client: &Client, cookie: &str) {
    let web = async |method: Method, path: &str, sent: Value, status: u16| -> Value {
        let request = client
            .request(method, format!("{URL}/api/tasks{path}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
            .json(&sent);
        check(request, status).await.json().await.unwrap()
    };
    let add = async |rule: &str, date: &str| -> String {
        let sent = json!({"content":"Overdue","due":{"string":rule,"date":date}});
        let made = web(Method::POST, "", sent, 201).await;
        made["task"]["id"].as_str().unwrap().to_owned()
    };
    // A date past tomorrow counts as tomorrow, so the next day is after that.
    let tomorrow = || Utc::now().date_naive() + TimeDelta::days(1);
    let expected = |before, next: &Value| {
        let next: chrono::NaiveDate = next.as_str().unwrap().parse().unwrap();
        // The date can change while this runs.
        assert!(
            next > before && next <= tomorrow() + TimeDelta::days(1),
            "{next}"
        );
    };
    let first = add("every day", "2000-01-01").await;
    let second = add("every day", "2026-01-12").await;
    let before = tomorrow();
    let closed = web(
        Method::POST,
        &format!("/{first}/close"),
        json!({"today":"9999-12-31","now":"10:00"}),
        200,
    )
    .await;
    expected(before, &closed["task"]["due"]["date"]);
    let bulk = json!({"action":"complete","taskIds":[second],"today":"9999-12-31","now":"10:00"});
    assert_eq!(web(Method::POST, "/bulk", bulk, 200).await["done"], 1);
    let request = client
        .get(format!("{URL}/api/tasks/{second}"))
        .header("cookie", cookie);
    let task: Value = check(request, 200).await.json().await.unwrap();
    expected(before, &task["task"]["due"]["date"]);
    // An earlier date is taken as it is.
    let third = add("every 3 weeks on mon, thu", "2020-01-06").await;
    let closed = web(
        Method::POST,
        &format!("/{third}/close"),
        json!({"today":"2026-03-02","now":"10:00"}),
        200,
    )
    .await;
    assert_eq!(closed["task"]["due"]["date"], "2026-03-05");
    for id in [first, second, third] {
        web(Method::DELETE, &format!("/{id}"), json!({}), 200).await;
    }
}
