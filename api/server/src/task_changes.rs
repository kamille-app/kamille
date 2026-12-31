//! Poll only local counters. Bun owns page-open Todoist sync scheduling.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(crate) fn mobile_changes(user_id: &str, revision: i32, previous: Option<&str>) -> Value {
    let account = URL_SAFE_NO_PAD.encode(Sha256::digest(user_id.as_bytes()));
    let cursor =
        URL_SAFE_NO_PAD.encode(json!(["task-changes", &account[..12], revision]).to_string());
    json!({"cursor": cursor, "changed": previous != Some(cursor.as_str())})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_current_bun_cursor_matches() {
        let cursor = "WyJ0YXNrLWNoYW5nZXMiLCJSRzk3LVBRZ01Fb1giLDdd";
        assert_eq!(
            mobile_changes("poll-user", 7, Some(cursor)),
            json!({"cursor": cursor, "changed": false})
        );
        for previous in [
            None,
            Some(""),
            Some("bad"),
            Some(format!("{cursor}=").as_str()),
        ] {
            assert_eq!(
                mobile_changes("poll-user", 7, previous),
                json!({"cursor": cursor, "changed": true})
            );
        }
        assert_eq!(
            mobile_changes("poll-user", 8, Some(cursor))["changed"],
            true
        );
        assert_eq!(mobile_changes("other", 7, Some(cursor))["changed"], true);
    }
}
