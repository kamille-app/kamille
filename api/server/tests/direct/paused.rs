//! Deleting an account on a server that must not save anything. Sign-in has a database login
//! of its own, which can delete an account on any server, so this needs a check.
use super::{
    check, client, database,
    direct_sharing::{Person, Way, body},
    start_behind, start_with,
};
use crate::direct_reads::trap;
use reqwest::Method;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::BTreeMap, time::Instant};

async fn everything(auth: &PgPool) -> BTreeMap<String, Value> {
    let found: Value = sqlx::query_scalar("SELECT paused_test.everything()")
        .fetch_one(auth)
        .await
        .unwrap();
    serde_json::from_value(found).unwrap()
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn a_server_that_cannot_save_keeps_every_account() {
    let (proxy, asked) = trap().await;
    let client = client();
    let auth_url = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let auth = PgPool::connect(&auth_url).await.unwrap();
    let server = start_behind(&client, &auth_url, false, Some(&proxy)).await;
    let owner = Person::sign_in(&client, &auth, "paused-owner", 0).await;
    drop(server);

    // All that older versions needed for the jobs is on, and so are push and pictures.
    let on = [
        "KAMILLE_STANDALONE",
        "KAMILLE_RUST_JOBS",
        "KAMILLE_RUST_BOOK_IMPORTS",
        "KAMILLE_RUST_LETTERBOXD",
        "KAMILLE_RUST_TODOIST",
        "KAMILLE_RUST_HARDCOVER",
        "KAMILLE_RUST_HEVY_EXPORT",
        "KAMILLE_RUST_GITHUB_SYNC",
        "KAMILLE_RUST_PUSH",
        "KAMILLE_RUST_PICTURES",
    ]
    .map(|name| (name, "1"));
    let server = start_with(&client, &auth_url, true, Some(&proxy), &on).await;
    body(owner.get(Way::App, "settings/account-deletion"), 200).await;
    body(owner.get(Way::Web, "account/delete"), 200).await;
    let before = everything(&auth).await;
    assert!(before["public.nutrition_water_logs"] != "0 ");
    let confirmed = |password: &str| {
        [
            (
                Way::App,
                "settings/account-deletion",
                json!({"confirmText":"paused_owner","password":password}),
            ),
            (
                Way::Web,
                "account/delete",
                json!({"confirmUsername":"paused_owner","password":password}),
            ),
        ]
    };
    // A wrong password gets the same answer, because nothing looks at it.
    for password in ["Café parity 42", "another password"] {
        for (way, path, sent) in confirmed(password) {
            let asked_at = Instant::now();
            let refused = body(owner.send(way, Method::POST, path, sent), 503).await;
            let code = refused["error"].get("code").unwrap_or(&refused["code"]);
            assert_eq!(code, "unavailable", "{refused}");
            assert!(asked_at.elapsed().as_secs() < 5);
        }
    }
    // Sign-in itself offers no such request.
    for path in ["auth/delete-user", "auth/delete-user/callback"] {
        let request = owner.send(Way::Web, Method::POST, path, json!({}));
        check(request, 404).await;
    }
    assert_eq!(everything(&auth).await, before);
    body(owner.get(Way::App, "settings"), 200).await;
    drop(server);

    // The same request deletes it where that is allowed.
    let _server = start_behind(&client, &auth_url, false, Some(&proxy)).await;
    let [(way, path, sent), _] = confirmed("Café parity 42");
    check(owner.send(way, Method::POST, path, sent), 204).await;
    check(owner.get(Way::App, "settings"), 401).await;
    assert_eq!(asked.lock().unwrap().join(" "), "");
}
