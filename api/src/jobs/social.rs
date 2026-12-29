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
use uuid::Uuid;

struct Message {
    subject: String,
    note: String,
    label: &'static str,
    url: String,
}

fn single_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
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
            let user = mail["username"].as_str().unwrap_or("").trim();
            let (link, path) = if (3..=30).contains(&user.len())
                && user.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                }) {
                ("View profile", format!("/u/{user}"))
            } else {
                ("Open Kamille", "/dashboard".into())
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
    let subject = format!("{name} {headline}");
    let mut note = format!("{subject}.");
    if kind == "comments" {
        let excerpt = single_line(mail["comment"].as_str()?);
        if !excerpt.is_empty() {
            note.push('\n');
            if excerpt.chars().count() > 140 {
                note.push_str(excerpt.chars().take(139).collect::<String>().trim_end());
                note.push('…');
            } else {
                note.push_str(&excerpt);
            }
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
}
