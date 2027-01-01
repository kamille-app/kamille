//! The mail that accounts get: inbox proofs, and notices after a proven reset or
//! change. Sending it, and whether it may be sent, is in `kamille_platform::mail`.
use super::*;
pub(crate) use kamille_platform::mail::{
    Delivery, notification_email, summary_email, worker_alert,
};
use kamille_platform::mail::{deliver, message};
pub use kamille_platform::mail::{mail_enabled, validate_mail};

/// Sends in the background, so that a slow email never holds up the change. Like
/// the notices about new devices, at most ten a day for each account.
pub(in crate::identity) fn password_changed(auth: Arc<Identity>, user: &str, to: String) {
    if hit("password-changed", user, 10, DAY).is_some() {
        return;
    }
    tokio::spawn(async move {
        if !send(&auth,&to,"Your Kamille password was changed",
            "The password of your Kamille account was changed. If you didn't do this, reset your password immediately from the sign-in page.",
            Some(("Sign in",&auth.origin))).await {
            tracing::warn!("Password change notice failed")
        }
    });
}

pub(super) async fn existing(auth: &Identity, to: &str) -> bool {
    send(auth,to,"You already have a Kamille account",
        "This email is already linked to a Kamille account. Sign in or request a password reset. If you didn't ask for this, ignore this email.",
        Some(("Open Kamille",&auth.origin))).await
}

pub(in crate::identity) async fn send(
    auth: &Identity,
    to: &str,
    subject: &str,
    note: &str,
    link: Option<(&str, &str)>,
) -> bool {
    let Some(to) = address(to) else { return false };
    let (html, text) = message(note, link);
    #[cfg(test)]
    super::integration::record(&to, subject, &text);
    deliver(&auth.client, &auth.origin, to, subject, html, text).await == Delivery::Sent
}

pub(crate) async fn check_in_email(recipient: &str) -> Delivery {
    notification_email(
        recipient,
        "Your weekly check-in is ready",
        "Your weekly nutrition check-in is ready to review.",
        "Review check-in",
        &format!("{}/dashboard/health?tab=strategy", crate::origin::public()),
    )
    .await
}

fn sync_key(provider: &str, account: &str) -> String {
    format!("{provider}\0{account}")
}

/// One email until the sync works again, or a day has passed, also when the person
/// starts each sync. `account` is the id of the connection or of its owner. A
/// connection that keeps changing sends at most five a day. The notification in
/// Kamille still shows every failure.
pub(crate) async fn sync_failed_email(provider: &str, account: &str, recipient: &str) {
    let key = sync_key(provider, account);
    if hit("sync-failed", &key, 1, DAY).is_some() || hit("sync-failures", &key, 5, DAY).is_some() {
        return;
    }
    let subject = format!("{provider} sync failed");
    let note = format!("Kamille could not sync {provider}. Check the connection and try again.");
    #[cfg(test)]
    super::integration::record(recipient, &subject, &note);
    let sent = notification_email(
        recipient,
        &subject,
        &note,
        "View connections",
        &format!("{}/dashboard/integrations", crate::origin::public()),
    )
    .await;
    if sent == Delivery::NotSent {
        refund("sync-failed", &key);
        refund("sync-failures", &key);
    }
}

/// The next failure of this connection is news again.
pub(crate) fn sync_worked(provider: &str, account: &str) {
    refund("sync-failed", &sync_key(provider, account));
}

#[cfg(test)]
mod tests {
    use super::*;

    // Nothing in these tests makes the start-up check, so their mail stays here.
    #[test]
    fn a_library_test_cannot_send_mail() {
        assert!(!super::mail_enabled());
    }

    #[tokio::test]
    async fn a_failing_sync_sends_one_email_until_it_works_again() {
        let to = "auth-email-parity+sync@example.com";
        let sent = || super::super::integration::subjects(to);
        for (provider, account) in [
            ("Hevy", "one"),
            ("Hevy", "one"),
            ("Strava", "one"),
            ("Hevy", "two"),
            ("Hevy", "one"),
            ("Strava", "one"),
        ] {
            sync_failed_email(provider, account, to).await;
        }
        let first = ["Hevy sync failed", "Strava sync failed", "Hevy sync failed"];
        assert_eq!(sent(), first);
        // Only the connection that worked again sends another one.
        sync_worked("Hevy", "one");
        for (provider, account) in [("Strava", "one"), ("Hevy", "two"), ("Hevy", "one")] {
            sync_failed_email(provider, account, to).await;
        }
        assert_eq!(sent().len(), 4);
        // A connection that works and fails in turns stops at five.
        for _ in 0..9 {
            sync_worked("Hevy", "one");
            sync_failed_email("Hevy", "one", to).await;
        }
        assert_eq!(sent().len(), 3 + 4);
    }

    #[tokio::test]
    async fn password_notices_stop_at_ten_a_day_for_each_account() {
        let pool = sqlx::PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        let auth = Arc::new(
            Identity::new(
                pool,
                b"synthetic-password-notice-test-secret",
                crate::identity::CookieName::LocalHttp,
            )
            .unwrap(),
        );
        let to = "auth-email-parity+password-notice@example.com";
        for (user, sent) in [("one", 10), ("two", 20)] {
            for _ in 0..12 {
                password_changed(auth.clone(), user, to.into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(super::super::integration::subjects(to).len(), sent);
        }
    }
}
