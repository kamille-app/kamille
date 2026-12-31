//! Common signed command format. Each route separately matches the action and method.
use crate::parse_uuid;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Deserialize, Serialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Photo {
    Reserve {
        now: String,
        upload_id: String,
        content_type: String,
        size_bytes: u32,
        day: String,
        bucket: String,
        region: String,
        http_base: String,
        cdn_base: Option<String>,
    },
    Claim {
        now: String,
        upload_id: String,
    },
    Attach {
        now: String,
        upload_id: String,
        copy_id: String,
        width: u16,
        height: u16,
    },
    Pick {
        now: String,
        picture_id: String,
        code: String,
    },
    Delete {
        now: String,
    },
}

impl Photo {
    pub(crate) fn checked(&self) -> Option<(&'static str, Value)> {
        let (action, now) = match self {
            Photo::Reserve {
                now,
                upload_id,
                content_type,
                size_bytes: 1..=10_485_760,
                day,
                ..
            } if matches!(
                content_type.as_str(),
                "image/jpeg" | "image/png" | "image/webp"
            ) && !day.contains('-')
                && crate::training_week::web_date(&day.replace('/', "-")).is_ok() =>
            {
                parse_uuid(upload_id)?;
                ("reserve", now)
            }
            Photo::Claim { now, upload_id } => {
                parse_uuid(upload_id)?;
                ("claim", now)
            }
            Photo::Attach {
                now,
                upload_id,
                copy_id,
                width: 1..=2048,
                height: 1..=2048,
            } if parse_uuid(upload_id)? != parse_uuid(copy_id)? => ("attach", now),
            Photo::Delete { now } => ("delete", now),
            Photo::Pick {
                now,
                picture_id,
                code,
            } if (4..=14).contains(&code.len()) && code.bytes().all(|v| v.is_ascii_digit()) => {
                parse_uuid(picture_id)?;
                ("pick", now)
            }
            _ => return None,
        };
        if now
            .parse::<DateTime<Utc>>()
            .ok()?
            .to_rfc3339_opts(SecondsFormat::Millis, true)
            != *now
        {
            return None;
        }
        let mut data = serde_json::to_value(self).ok()?;
        data.as_object_mut()?.remove("action");
        Some((action, data))
    }
}
