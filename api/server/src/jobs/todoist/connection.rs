//! Connecting and disconnecting Todoist.
use super::text;
use crate::{integration_key::Key, origin};
use kamille_platform::{outside, settings};
use reqwest::Client;
use serde_json::{Value, json};
use std::time::Duration;

pub(super) fn client() -> Option<Client> {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Kamille/1.0")
        .build()
        .ok()
}
pub(super) async fn bounded(mut r: reqwest::Response, limit: usize) -> Option<Value> {
    let mut buf = vec![];
    while let Some(c) = r.chunk().await.ok()? {
        if buf.len() + c.len() > limit {
            return None;
        }
        buf.extend_from_slice(&c)
    }
    serde_json::from_slice(&buf).ok()
}
async fn send(r: reqwest::RequestBuilder) -> Option<Value> {
    bounded(r.send().await.ok()?.error_for_status().ok()?, 65536).await
}
pub(super) fn tokens(key: &Key, v: &Value) -> Option<Value> {
    let (a, iv) = key.seal(text(&v["access_token"])?)?;
    let seconds = v["expires_in"]
        .as_i64()
        .filter(|x| *x > 0)
        .unwrap_or(315360000);
    if seconds > i32::MAX as i64 {
        return None;
    }
    let mut d = json!({"access":a,"iv":iv,"seconds":seconds,"type":text(&v["token_type"]).unwrap_or("Bearer"),
 "scope":text(&v["scope"]).unwrap_or("data:read_write,data:delete,project:delete")});
    if let Some(token) = text(&v["refresh_token"]) {
        let (r, n) = key.seal(token)?;
        d["refresh"] = json!(r);
        d["nonce"] = json!(n);
    }
    Some(d)
}
fn external_id(v: &Value) -> Option<String> {
    let s = if let Some(id) = v.as_u64() {
        id.to_string()
    } else {
        text(v)?.to_string()
    };
    (s != "0" && s.len() <= 128 && !s.chars().any(char::is_control)).then_some(s)
}

/// Exchange the code of a callback for what is stored of the connection.
pub(in crate::jobs) async fn exchange(data: &Value) -> Option<Value> {
    let key = Key::load()?;
    let c = client()?;
    let (id, secret) = settings::credentials("todoist")?;
    let found = send(
        c.post(outside::service(
            "https://api.todoist.com/oauth/access_token",
        ))
        .form(&[
            ("client_id", id.as_str()),
            ("client_secret", secret.as_str()),
            ("code", text(&data["code"])?),
            ("redirect_uri", origin::callback("todoist").as_str()),
        ]),
    )
    .await?;
    let mut d = tokens(&key, &found)?;
    let me = send(
        c.post(outside::service("https://api.todoist.com/api/v1/sync"))
            .bearer_auth(text(&found["access_token"])?)
            .form(&[("sync_token", "*"), ("resource_types", r#"["user"]"#)]),
    )
    .await?;
    d["profile"] = json!(external_id(&me["user"]["id"])?);
    Some(d)
}

pub(in crate::jobs) async fn revoke(access: &str) -> Option<()> {
    let (id, secret) = settings::credentials("todoist")?;
    client()?
        .post(outside::service("https://api.todoist.com/api/v1/revoke"))
        .basic_auth(id, Some(secret))
        .form(&[("token", access), ("token_type_hint", "access_token")])
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supports_legacy_and_rotating_todoist_grants() {
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let d = tokens(&key, &json!({"access_token":"one"})).unwrap();
        assert!(d["refresh"].is_null());
        assert_eq!(d["seconds"], 315360000);
        let d = tokens(
            &key,
            &json!({"access_token":"one","refresh_token":"two","expires_in":3600}),
        )
        .unwrap();
        assert_eq!(
            key.open(text(&d["refresh"]).unwrap(), text(&d["nonce"]).unwrap())
                .unwrap(),
            "two"
        );
        assert_eq!(d["seconds"], 3600);
    }
}
