//! Provider callbacks are authorized by the API. The OAuth secrets and
//! provider tokens never enter Redis or the public response.
use crate::integration_key::Key;
use reqwest::Client;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}
pub(super) fn client() -> Option<Client> {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Kamille/1.0")
        .build()
        .ok()
}
fn packet(key: &Key, t: &Value) -> Option<Value> {
    let raw = key.open(text(&t["cipher"])?, text(&t["nonce"])?)?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    if ["provider", "user", "id", "operation"]
        .iter()
        .any(|k| text(&t[*k]).is_none() || t[*k] != v[*k])
        || t["operation"] != "link"
    {
        return None;
    }
    let code = text(&v["data"]["code"])?;
    if code.encode_utf16().count() > 2048 || code.chars().any(char::is_control) {
        return None;
    }
    match text(&t["provider"])? {
        "hardcover" => {
            let s = text(&v["data"]["verifier"])?;
            if s.len() != 43
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return None;
            }
        }
        "todoist" => (),
        _ => return None,
    }
    Some(v["data"].clone())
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
pub(super) fn todoist_tokens(key: &Key, v: &Value) -> Option<Value> {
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
async fn exchange(t: &Value) -> Option<Value> {
    let key = Key::load()?;
    let v = packet(&key, t)?;
    let c = client()?;
    let code = text(&v["code"])?;
    if t["provider"] == "hardcover" {
        let tokens = send(
            c.post("https://api.hardcover.app/oauth2/token")
                .basic_auth(
                    env("HARDCOVER_CLIENT_ID")?,
                    Some(env("HARDCOVER_CLIENT_SECRET")?),
                )
                .form(&[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("code_verifier", text(&v["verifier"])?),
                    (
                        "redirect_uri",
                        crate::origin::callback("hardcover").as_str(),
                    ),
                ]),
        )
        .await?;
        let (access, mut d) = super::hardcover::account::replacement(&key, &Value::Null, &tokens)?;
        let me = send(
            c.post("https://api.hardcover.app/v1/graphql")
                .bearer_auth(access)
                .json(&json!({"query":"query KamilleMe { me(limit: 1) { id } }"})),
        )
        .await?;
        if !me["errors"].is_null() && me["errors"] != json!([]) {
            return None;
        }
        let profile = external_id(&me["data"]["me"][0]["id"])?;
        profile.parse::<i32>().ok().filter(|n| *n > 0)?;
        d["profile"] = json!(profile);
        Some(d)
    } else {
        let tokens = send(c.post("https://api.todoist.com/oauth/access_token").form(&[
            ("client_id", env("TODOIST_CLIENT_ID")?.as_str()),
            ("client_secret", env("TODOIST_CLIENT_SECRET")?.as_str()),
            ("code", code),
            ("redirect_uri", crate::origin::callback("todoist").as_str()),
        ]))
        .await?;
        let mut d = todoist_tokens(&key, &tokens)?;
        let me = send(
            c.post("https://api.todoist.com/api/v1/sync")
                .bearer_auth(text(&tokens["access_token"])?)
                .form(&[("sync_token", "*"), ("resource_types", r#"["user"]"#)]),
        )
        .await?;
        d["profile"] = json!(external_id(&me["user"]["id"])?);
        Some(d)
    }
}
async fn revoke(t: &Value) -> Option<()> {
    let v = &t["revoke"];
    let access = Key::load()?.open(text(&v["cipher"])?, text(&v["iv"])?)?;
    let (url, id, secret) = if t["provider"] == "hardcover" {
        (
            "https://api.hardcover.app/oauth2/revoke",
            env("HARDCOVER_CLIENT_ID")?,
            env("HARDCOVER_CLIENT_SECRET")?,
        )
    } else {
        (
            "https://api.todoist.com/api/v1/revoke",
            env("TODOIST_CLIENT_ID")?,
            env("TODOIST_CLIENT_SECRET")?,
        )
    };
    client()?
        .post(url)
        .basic_auth(id, Some(secret))
        .form(&[
            ("token", access.as_str()),
            ("token_type_hint", "access_token"),
        ])
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    Some(())
}
pub(super) async fn drain(db: &PgPool) -> Result<bool, ()> {
    let Some(t) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_library_ticket()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(false);
    };
    if t["operation"] == "unlink" {
        if !t["revoke"].is_null() && revoke(&t).await.is_none() {
            tracing::warn!("provider revoke could not be confirmed after local disconnect")
        }
    } else {
        let id: Uuid = serde_json::from_value(t["id"].clone()).map_err(|_| ())?;
        let d = exchange(&t).await.unwrap_or_else(|| json!({}));
        sqlx::query("SELECT public.kamille_worker_library_connect($1,$2)")
            .bind(id)
            .bind(d)
            .execute(db)
            .await
            .map_err(|_| ())?;
    }
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_identity_and_verifier() {
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let mut t = json!({"id":"job","provider":"hardcover","operation":"link","user":"u"});
        let mut plain = t.clone();
        plain["data"] = json!({"code":"once","verifier":"x".repeat(43)});
        let (a, n) = key.seal(&plain.to_string()).unwrap();
        t["cipher"] = json!(a);
        t["nonce"] = json!(n);
        assert_eq!(packet(&key, &t).unwrap(), plain["data"]);
        let mut relayed = t.clone();
        relayed["provider"] = json!("todoist");
        assert!(packet(&key, &relayed).is_none());
        plain["data"]["verifier"] = json!("bad");
        let (a, n) = key.seal(&plain.to_string()).unwrap();
        t["cipher"] = json!(a);
        t["nonce"] = json!(n);
        assert!(packet(&key, &t).is_none());
    }
    #[test]
    fn supports_legacy_and_rotating_todoist_grants() {
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let d = todoist_tokens(&key, &json!({"access_token":"one"})).unwrap();
        assert!(d["refresh"].is_null());
        assert_eq!(d["seconds"], 315360000);
        let d = todoist_tokens(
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
