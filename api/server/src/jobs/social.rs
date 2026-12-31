//! Commit the inbox and email rate limits before best-effort fanout. Never
//! replay the event after a network error. The bell remains authoritative.
use crate::identity::{Delivery, notification_email};
use bullmq::{
    Queue,
    types::{BackoffStrategy, RemoveOnFinish},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

struct Message {
    subject: String,
    note: String,
    label: &'static str,
    url: String,
}

fn single_line(value: &str) -> String {
    // Invisible marks can turn the direction of the text around them. Keep the
    // joiners, which emoji and some scripts need.
    let hidden = |c| matches!(c, '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    value
        .split(|c: char| c.is_whitespace() || c.is_control())
        .map(|word| word.replace(hidden, ""))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let start: String = text.chars().take(max - 1).collect();
    format!("{}…", start.trim_end())
}

/// The name in its plain form on one line, without marks that nobody can see.
fn plain(name: &str) -> String {
    let unseen = |c| {
        matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{feff}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
    };
    // Full-width and similar letters become ordinary ones here.
    let name: String = name.nfkc().filter(|c| !unseen(*c)).collect();
    single_line(&name).replace(['"', '“', '”', '„', '«', '»'], "'")
}

/// Mail programs turn these into links. Some characters only look like the dots,
/// slashes and colons of an address.
fn has_address(name: &str) -> bool {
    let dot = |c| {
        matches!(
            c,
            '.' | '\u{3002}'
                | '\u{6d4}'
                | '\u{701}'
                | '\u{702}'
                | '\u{a4f8}'
                | '\u{a60e}'
                | '\u{10a50}'
                | '\u{1d16d}'
        )
    };
    let mark = |c| {
        matches!(
            c,
            '/' | '\\'
                | '@'
                | ':'
                | '\u{2041}'
                | '\u{2044}'
                | '\u{2215}'
                | '\u{2216}'
                | '\u{2571}'
                | '\u{27cb}'
                | '\u{27cd}'
                | '\u{29f5}'
                | '\u{29f8}'
                | '\u{29f9}'
                | '\u{589}'
                | '\u{5c3}'
                | '\u{205a}'
                | '\u{2236}'
                | '\u{a789}'
        )
    };
    name.contains(mark)
        || name.split(' ').any(|word| {
            // Initials like J.R. have single letters between the dots.
            word.split(dot)
                .skip(1)
                .any(|part| part.chars().filter(|c| c.is_alphanumeric()).count() > 1)
        })
}

/// Phones turn these into links too. Seven digits with no letter in between are
/// enough, so a birthday can be one: then the username is shown instead.
fn has_phone_number(name: &str) -> bool {
    name.split(char::is_alphabetic)
        .any(|part| part.chars().filter(|c| c.is_numeric()).count() >= 7)
}

fn handle(mail: &Value) -> Option<&str> {
    let user = mail["username"].as_str()?.trim();
    let valid = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-');
    ((3..=30).contains(&user.len()) && user.bytes().all(valid)).then_some(user)
}

/// The recipient may not know who sent a friend request. Keep the chosen name
/// short, quote it in the text and put the username beside it.
fn requester(mail: &Value) -> (String, String) {
    let name = plain(mail["name"].as_str().unwrap_or_default());
    let shown = !name.is_empty() && !has_address(&name) && !has_phone_number(&name);
    let name = shown.then(|| shorten(&name, 40));
    let user = handle(mail).map(|user| format!("@{user}"));
    match (name, user) {
        (Some(name), Some(user)) => (name.clone(), format!("“{name}” ({user})")),
        (Some(name), None) => (name.clone(), format!("“{name}”")),
        (None, Some(user)) => (user.clone(), user),
        (None, None) => ("Someone".into(), "Someone".into()),
    }
}

fn message(mail: &Value) -> Option<Message> {
    let name = ["name", "username"]
        .iter()
        .filter_map(|k| mail[*k].as_str())
        .map(single_line)
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| "Someone".into());
    let kind = mail["kind"].as_str()?;
    let (headline, label, path) = match kind {
        "followRequests" => (
            "sent you a friend request".into(),
            "View friend requests",
            "/dashboard/settings/social#friend-requests".into(),
        ),
        "follows" => {
            let (link, path) = match handle(mail) {
                Some(user) => ("View profile", format!("/u/{user}")),
                None => ("Open Kamille", "/dashboard".into()),
            };
            ("accepted your friend request".into(), link, path)
        }
        "likes" | "comments" => {
            let verb = if kind == "likes" {
                "liked"
            } else {
                "commented on"
            };
            if let Some(key) = mail["subject"]["updateKey"].as_str() {
                let query = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("update", key)
                    .finish();
                (
                    format!("{verb} your update"),
                    "View in Feed",
                    format!("/dashboard/feed?{query}"),
                )
            } else {
                let id = mail["subject"]["activityId"]
                    .as_str()?
                    .parse::<Uuid>()
                    .ok()?;
                (
                    format!("{verb} your workout"),
                    "View workout",
                    format!("/dashboard/fitness/workouts/{id}"),
                )
            }
        }
        _ => return None,
    };
    let (name, quoted) = if kind == "followRequests" {
        requester(mail)
    } else {
        (name.clone(), name)
    };
    let subject = format!("{name} {headline}");
    let mut note = format!("{quoted} {headline}.");
    if kind == "comments" {
        let excerpt = single_line(mail["comment"].as_str()?);
        if !excerpt.is_empty() {
            note.push('\n');
            note.push_str(&shorten(&excerpt, 140));
        }
    }
    Some(Message {
        subject,
        note,
        label,
        url: format!("{}{path}", crate::origin::public()),
    })
}

async fn email(mail: &Value) -> Result<(), ()> {
    if mail.is_null() {
        return Ok(());
    }
    let to = mail["to"].as_str().ok_or(())?;
    let m = message(mail).ok_or(())?;
    match notification_email(to, &m.subject, &m.note, m.label, &m.url).await {
        Delivery::Sent | Delivery::Permanent | Delivery::Suppressed => Ok(()),
        Delivery::NotSent | Delivery::Unknown => Err(()),
    }
}

pub(super) async fn alert(push: &Queue, item: &Value) -> Result<(), ()> {
    let Some(devices) = item["devices"].as_array().filter(|d| !d.is_empty()) else {
        return Ok(());
    };
    let notice = item["notice"]
        .as_str()
        .ok_or(())?
        .parse::<Uuid>()
        .map_err(|_| ())?;
    let at = item["at"].as_i64().ok_or(())?;
    let mut failed = false;
    for device in devices {
        let device = device.as_str().ok_or(())?.parse::<Uuid>().map_err(|_| ())?;
        failed |= push
            .add(
                "push-alert",
                json!({"deviceId":device,"notificationId":notice,"at":at}),
            )
            .attempts(6)
            .backoff(BackoffStrategy::Custom("asked".into()))
            .remove_on_complete(RemoveOnFinish::Count(100))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await
            .is_err();
    }
    if failed { Err(()) } else { Ok(()) }
}

pub(super) async fn drain(db: &PgPool, push: &Queue, enabled: bool) -> Result<bool, ()> {
    let cleaned = sqlx::query_scalar::<_, i32>("SELECT public.kamille_worker_social_cleanup()")
        .fetch_one(db)
        .await
        .map_err(|_| ())?;
    // Finish this delivery before claiming another. A later SQL failure
    // must never cancel fanout for an already committed inbox item.
    let item =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_social_alert($1)")
            .bind(enabled)
            .fetch_one(db)
            .await
            .map_err(|_| ())?;
    let Some(item) = item else {
        return Ok(cleaned > 0);
    };
    let (mail, queued) = tokio::join!(
        email(&item["mail"]),
        tokio::time::timeout(Duration::from_secs(2), alert(push, &item))
    );
    if mail.is_err() {
        tracing::warn!("social email failed");
    }
    if !matches!(queued, Ok(Ok(()))) {
        tracing::warn!("social device enqueue failed");
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn email_is_one_line_and_links_are_local() {
        let msg=message(&json!({"kind":"comments","name":" Jane\r\nDoe ","comment":"💚".repeat(150),"subject":{"updateKey":"book:1&x=2"}})).unwrap();
        assert_eq!(msg.subject, "Jane Doe commented on your update");
        assert_eq!(msg.note.lines().last().unwrap().chars().count(), 140);
        assert!(msg.note.ends_with('…'));
        assert_eq!(
            msg.url,
            format!(
                "{}/dashboard/feed?update=book%3A1%26x%3D2",
                crate::origin::public()
            )
        );
        let msg =
            message(&json!({"kind":"follows","name":"Jane","username":"../outside"})).unwrap();
        assert_eq!(msg.url, format!("{}/dashboard", crate::origin::public()));
        assert!(message(&json!({"kind":"likes","subject":{"activityId":"?"}})).is_none());
    }

    #[test]
    fn a_friend_request_quotes_a_short_name() {
        let long = "Maximiliana ".repeat(9);
        let short = "Maximiliana Maximiliana Maximiliana Max…";
        let both = format!("“{short}” (@jane_1)");
        for (name, username, subject, text) in [
            ("Jane Doe", "jane_1", "Jane Doe", "“Jane Doe” (@jane_1)"),
            (
                "Jane\r\nBcc:\u{7}\u{202e}Doe",
                "jane_1",
                "@jane_1",
                "@jane_1",
            ),
            (
                "Jane\r\n\u{7}\u{202e} Doe",
                "jane_1",
                "Jane Doe",
                "“Jane Doe” (@jane_1)",
            ),
            (&long, "jane_1", short, &both),
            ("Jane “JD” Doe", "Jane!", "Jane 'JD' Doe", "“Jane 'JD' Doe”"),
            (
                "J.R. Doe Jr.",
                "jane_1",
                "J.R. Doe Jr.",
                "“J.R. Doe Jr.” (@jane_1)",
            ),
            ("See https://site.test", "jane_1", "@jane_1", "@jane_1"),
            ("Visit site.test now", "jane_1", "@jane_1", "@jane_1"),
            ("Zoë 👋", "jane_1", "Zoë 👋", "“Zoë 👋” (@jane_1)"),
            ("Ｊａｎｅ", "jane_1", "Jane", "“Jane” (@jane_1)"),
            (
                "\u{202e}Ja\u{200b}ne\u{2066} D\u{ad}oe\u{200d}",
                "jane_1",
                "Jane Doe",
                "“Jane Doe” (@jane_1)",
            ),
            (" \u{200b} ", "", "Someone", "Someone"),
        ] {
            let mail = json!({"kind":"followRequests","name":name,"username":username});
            let mail = message(&mail).unwrap();
            assert_eq!(mail.subject, format!("{subject} sent you a friend request"));
            assert_eq!(mail.note, format!("{text} sent you a friend request."));
        }
    }

    #[test]
    fn an_address_in_a_name_is_found_in_other_spellings() {
        for name in [
            "ｓｉｔｅ．ｔｅｓｔ",
            "site。test",
            "site｡test",
            "site․test",
            "site﹒test",
            "site\u{a4f8}test",
            "site.\u{200d}test",
            "site\u{200b}.\u{2060}test",
            "site\u{202e}.test",
            "site.\u{301}test",
            "𝓼𝓲𝓽𝓮.𝓽𝓮𝓼𝓽",
            "site.тест",
            "https:／／site",
            "https：∕∕site",
            "site⁄path",
            "site⧸path",
            "jane＠site",
            "jane﹫site",
        ] {
            let mail = json!({"kind":"followRequests","name":name,"username":"jane_1"});
            let mail = message(&mail).unwrap();
            assert_eq!(mail.subject, "@jane_1 sent you a friend request", "{name}");
        }
        for name in [
            "J.R. Doe",
            "Dr. Jane Doe",
            "José-María",
            "ジェーン・ドウ",
            "O'Neil",
        ] {
            assert!(!has_address(&plain(name)), "{name}");
        }
    }

    #[test]
    fn a_phone_number_in_a_name_is_not_shown() {
        for name in [
            "+1 (555) 010-0199",
            "555-0199",
            "555 01 99",
            "5550199",
            "Call 555 010 0199 now",
            "Jane 555\u{2011}010\u{2013}0199",
            "555\u{200b}01\u{2060}99",
            "５５５０１９９",
            "٥٥٥٠١٩٩",
            "5️⃣5️⃣5️⃣0️⃣1️⃣9️⃣9️⃣",
        ] {
            let mail = json!({"kind":"followRequests","name":name,"username":"jane_1"});
            let mail = message(&mail).unwrap();
            assert_eq!(mail.subject, "@jane_1 sent you a friend request", "{name}");
        }
        for name in [
            "Jane 2",
            "Jane 007",
            "Jane Doe 1990",
            "Jane 12-1990",
            "Jane 123456",
            "Jane 1st of 1000 and 2000",
            "R2D2 C3PO",
            "4 Jane 5 Doe 678",
            "三宅 一生",
        ] {
            let mail = json!({"kind":"followRequests","name":name,"username":"jane_1"});
            let mail = message(&mail).unwrap();
            assert!(mail.subject.starts_with(name), "{name}: {}", mail.subject);
        }
    }
}
