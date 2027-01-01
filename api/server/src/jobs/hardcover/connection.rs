//! Connecting and disconnecting Hardcover.
use super::account::{bounded, client, replacement};
use crate::{integration_key::Key, origin};
use kamille_platform::{outside, settings};
use serde_json::{Value, json};

// As it came: a code or an id is not trimmed.
fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
async fn send(r: reqwest::RequestBuilder) -> Option<Value> {
    let response = r.send().await.ok()?.error_for_status().ok()?;
    bounded(response, 65536).await.ok()
}

fn verifier(data: &Value) -> Option<&str> {
    text(&data["verifier"]).filter(|s| {
        s.len() == 43
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

/// The id of an account, which is a number for the library.
fn profile(v: &Value) -> Option<String> {
    let id = match v.as_u64() {
        Some(id) => id.to_string(),
        None => text(v)?.to_owned(),
    };
    id.parse::<i32>().is_ok_and(|n| n > 0).then_some(id)
}

/// Exchange the code of a callback for what is stored of the connection.
pub(in crate::jobs) async fn exchange(data: &Value) -> Option<Value> {
    let key = Key::load()?;
    let c = client()?;
    let (id, secret) = settings::credentials("hardcover")?;
    let tokens = send(
        c.post(outside::service("https://api.hardcover.app/oauth2/token"))
            .basic_auth(id, Some(secret))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", text(&data["code"])?),
                ("code_verifier", verifier(data)?),
                ("redirect_uri", origin::callback("hardcover").as_str()),
            ]),
    )
    .await?;
    let (access, mut d) = replacement(&key, &Value::Null, &tokens)?;
    let me = send(
        c.post(outside::service("https://api.hardcover.app/v1/graphql"))
            .bearer_auth(access)
            .json(&json!({"query":"query KamilleMe { me(limit: 1) { id } }"})),
    )
    .await?;
    if !me["errors"].is_null() && me["errors"] != json!([]) {
        return None;
    }
    d["profile"] = json!(profile(&me["data"]["me"][0]["id"])?);
    Some(d)
}

pub(in crate::jobs) async fn revoke(access: &str) -> Option<()> {
    let (id, secret) = settings::credentials("hardcover")?;
    client()?
        .post(outside::service("https://api.hardcover.app/oauth2/revoke"))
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
    fn requires_a_verifier_and_a_number() {
        assert!(verifier(&json!({"verifier":"x".repeat(43)})).is_some());
        for bad in [json!("bad"), json!(" ".repeat(43)), Value::Null] {
            assert!(verifier(&json!({"verifier":bad})).is_none());
        }
        assert_eq!(profile(&json!(7)).as_deref(), Some("7"));
        assert_eq!(profile(&json!("7")).as_deref(), Some("7"));
        for bad in [
            json!(0),
            json!(-7),
            json!("7 "),
            json!("me"),
            json!(3_000_000_000_u64),
        ] {
            assert!(profile(&bad).is_none());
        }
    }
}
