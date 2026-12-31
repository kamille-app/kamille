//! Read-only information for the app's confirmation dialog. The deletion
//! itself checks everything again and always requires fresh proof.
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::FromRow;

#[derive(FromRow)]
pub(crate) struct Status {
    has_password: Option<bool>,
    last_admin: bool,
}

impl Status {
    pub(crate) fn body(
        self,
        username: &str,
        is_admin: bool,
        until: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Option<Value> {
        let proof = if self.has_password? {
            "password"
        } else {
            "recent_sign_in"
        };
        let last_admin = is_admin && self.last_admin;
        let recent = until > now;
        let deadline = until.to_rfc3339_opts(SecondsFormat::Millis, true);
        Some(json!({
            "confirmText": username,
            "proof": proof,
            "isRecentSignIn": recent,
            "recentSignInUntil": deadline,
            "isLastAdmin": last_admin,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_has_its_own_fields_and_expires_at_the_deadline() {
        let until = "2026-12-20T09:15:00.123Z".parse().unwrap();
        let row = || Status {
            has_password: Some(true),
            last_admin: true,
        };
        let before = until - chrono::Duration::milliseconds(1);
        assert_eq!(
            row().body("Sam", false, until, before),
            Some(json!({
                "confirmText": "Sam", "proof": "password", "isRecentSignIn": true,
                "recentSignInUntil": "2026-12-20T09:15:00.123Z", "isLastAdmin": false
            }))
        );
    }

    #[test]
    fn an_ambiguous_password_has_no_body() {
        let now = Utc::now();
        let row = |has_password| Status {
            has_password,
            last_admin: false,
        };
        assert!(row(None).body("sam", false, now, now).is_none());
        assert_eq!(
            row(Some(false)).body("sam", false, now, now).unwrap()["proof"],
            "recent_sign_in"
        );
    }
}
