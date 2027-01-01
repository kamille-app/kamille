//! Tokens and codes of Spotify, encrypted as the database has them.
use crate::core::{
    answers::{Ticket, Tokens},
    spotify::{Error, Result, text},
};
use kamille_platform::integration_key::Key;
use serde_json::{Value, json};

pub(crate) fn access(key: &Key, tokens: &Tokens) -> Result<String> {
    open(key, &tokens.access, &tokens.iv).ok_or(Error::Unavailable)
}
pub(crate) fn refresh(key: &Key, tokens: &Tokens) -> Result<String> {
    open(key, &tokens.refresh, &tokens.nonce).ok_or(Error::Unavailable)
}
fn open(key: &Key, cipher: &Option<String>, iv: &Option<String>) -> Option<String> {
    key.open(cipher.as_deref()?, iv.as_deref()?)
}

/// What Spotify answered to a grant, for the database. Without a new refresh token the
/// `previous` one stays.
pub(crate) fn encrypt(key: &Key, v: &Value, previous: Option<&str>) -> Result<Value> {
    let seal = |token: Option<&str>| key.seal(token?);
    let (access, iv) = seal(text(&v["access_token"])).ok_or(Error::Unavailable)?;
    let refresh = text(&v["refresh_token"]).or(previous);
    let (refresh, nonce) = seal(refresh).ok_or(Error::Unavailable)?;
    let seconds = v["expires_in"]
        .as_i64()
        .filter(|n| (1..=i32::MAX as i64).contains(n))
        .ok_or(Error::Unavailable)?;
    Ok(json!({"access":access,"iv":iv,"refresh":refresh,"nonce":nonce,"seconds":seconds}))
}

/// The code of a ticket, if it was encrypted for this very one.
pub(crate) fn code(key: &Key, ticket: &Ticket) -> Option<String> {
    let plain = open(key, &ticket.cipher, &ticket.nonce)?;
    let v: Value = serde_json::from_str(&plain).ok()?;
    if v["id"] != json!(ticket.id)
        || v["user"] != ticket.user
        || v["provider"] != "spotify"
        || v["operation"] != "link"
        || ticket.operation != "link"
    {
        return None;
    }
    text(&v["data"]["code"])
        .filter(|s| s.encode_utf16().count() <= 2048 && !s.chars().any(char::is_control))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn key() -> Key {
        Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap()
    }

    #[test]
    fn a_code_works_only_for_its_own_ticket() {
        let id = Uuid::from_u128(1);
        let good = json!({"id":id,"user":"me","provider":"spotify","operation":"link","data":{"code":"c"}});
        let code = |changes: Value| {
            let mut sealed = good.clone();
            let changes = changes.as_object().unwrap().clone();
            sealed.as_object_mut().unwrap().extend(changes);
            let (cipher, nonce) = key().seal(&sealed.to_string()).unwrap();
            let ticket =
                json!({"id":id,"user":"me","operation":"link","cipher":cipher,"nonce":nonce});
            super::code(&key(), &serde_json::from_value(ticket).unwrap())
        };
        assert_eq!(code(json!({})).as_deref(), Some("c"));
        for other in [
            json!({"id":Uuid::from_u128(2)}),
            json!({"user":"them"}),
            json!({"provider":"strava"}),
            json!({"operation":"unlink"}),
            json!({"data":{"code":""}}),
            json!({"data":{"code":"c\n"}}),
            json!({"data":{"code":"c".repeat(2049)}}),
        ] {
            assert_eq!(code(other.clone()), None, "{other:.80}");
        }
    }

    #[test]
    fn a_refresh_token_stays_until_there_is_a_new_one() {
        let refresh = |answer: Value, previous| {
            let sealed = encrypt(&key(), &answer, previous)?;
            let text = |name: &str| sealed[name].as_str().unwrap();
            Ok(key().open(text("refresh"), text("nonce")).unwrap())
        };
        let answer = json!({"access_token":"a","expires_in":3600});
        assert_eq!(refresh(answer.clone(), Some("old")), Ok("old".into()));
        assert_eq!(refresh(answer.clone(), None), Err(Error::Unavailable));
        let mut new = answer.clone();
        new["refresh_token"] = json!("new");
        assert_eq!(refresh(new, Some("old")), Ok("new".into()));
        for seconds in [json!(0), json!("3600"), json!(1i64 << 31)] {
            let mut wrong = answer.clone();
            wrong["expires_in"] = seconds;
            assert_eq!(refresh(wrong, Some("old")), Err(Error::Unavailable));
        }
    }
}
