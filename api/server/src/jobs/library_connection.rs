//! Provider callbacks are authorized by the API. The OAuth secrets and
//! provider tokens never enter Redis or the public response.
//! What a service is asked is in hardcover/connection.rs and todoist/connection.rs.
use crate::integration_key::Key;
use kamille_platform::{connections::waits_until, database::scalar, jobs::ends::connect};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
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
    Some(v["data"].clone())
}

/// The next connection to make or to end. The feature of the service asks it: `exchange`
/// gets its name and the data of the callback, `revoke` its name and the token to end.
pub(super) async fn drain<E, R>(
    db: &PgPool,
    exchange: impl Fn(String, Value) -> E,
    revoke: impl Fn(String, String) -> R,
) -> Result<bool, ()>
where
    E: Future<Output = Option<Value>>,
    R: Future<Output = Option<()>>,
{
    let ticket = scalar::<Option<Value>>("SELECT public.kamille_worker_library_ticket()");
    let Some(t) = ticket.fetch_one(db).await.map_err(|_| ())? else {
        return Ok(false);
    };
    let until = waits_until(text(&t["cipher"]), text(&t["nonce"]));
    let provider = text(&t["provider"]).unwrap_or_default().to_owned();
    if t["operation"] == "unlink" {
        if !t["revoke"].is_null() {
            let done = match access(&t["revoke"]) {
                Some(access) => revoke(provider, access).await,
                None => None,
            };
            if done.is_none() {
                tracing::warn!("provider revoke could not be confirmed after local disconnect")
            }
        }
    } else {
        let id: Uuid = serde_json::from_value(t["id"].clone()).map_err(|_| ())?;
        let d = match Key::load().and_then(|key| packet(&key, &t)) {
            Some(data) => exchange(provider, data).await,
            None => None,
        };
        let d = d.unwrap_or_else(|| json!({}));
        let service = match text(&t["provider"]) {
            Some("todoist") => "Todoist",
            _ => "Hardcover",
        };
        // Hardcover and Todoist share this loop. `connect` ends before the next person has
        // waited for too long.
        connect(service, until, || {
            let save = scalar::<bool>("SELECT public.kamille_worker_library_connect($1,$2)")
                .bind(id)
                .bind(&d)
                .fetch_one(db);
            async { save.await.map(|open| open.then_some(())) }
        })
        .await;
    }
    Ok(true)
}
fn access(sealed: &Value) -> Option<String> {
    Key::load()?.open(text(&sealed["cipher"])?, text(&sealed["iv"])?)
}
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_identity_and_a_short_code() {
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
        plain["data"]["code"] = json!("x".repeat(2049));
        let (a, n) = key.seal(&plain.to_string()).unwrap();
        t["cipher"] = json!(a);
        t["nonce"] = json!(n);
        assert!(packet(&key, &t).is_none());
    }
}
