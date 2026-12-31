//! The mail that accounts get: inbox proofs, and notices after a proven reset or
//! change. Sending it, and whether it may be sent, is in `kamille_platform::mail`.
use super::*;
pub(crate) use kamille_platform::mail::{
    Delivery, notification_email, summary_email, worker_alert,
};
use kamille_platform::mail::{deliver, message};
pub use kamille_platform::mail::{mail_enabled, validate_mail};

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

#[cfg(test)]
mod tests {
    // Nothing in these tests makes the start-up check, so their mail stays here.
    #[test]
    fn a_library_test_cannot_send_mail() {
        assert!(!super::mail_enabled());
    }
}
