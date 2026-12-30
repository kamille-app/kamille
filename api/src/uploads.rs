//! The gateway checks the object before claiming it. No object credentials,
//! signed URLs or permission to publish a file cross this boundary.
use crate::parse_uuid;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reservation {
    id: String,
    size_bytes: u32,
    content_type: String,
    day: String,
    bucket: String,
    region: String,
    http_base: String,
    cdn_base: Option<String>,
    category: String,
    filename: String,
    slug: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Claim {
    id: String,
    size_bytes: u32,
    content_type: String,
    etag: Option<String>,
}

/// What the app reserves for a progress photo is checked as on the website.
pub(crate) fn reservation(bytes: &[u8]) -> Option<(Uuid, Value)> {
    let (id, _, data) = command("/api/uploads/presign", bytes)?;
    (data["category"] == "progress").then_some((id, data))
}

pub(crate) fn command(path: &str, bytes: &[u8]) -> Option<(Uuid, &'static str, Value)> {
    let (action, mut data) = match path {
        "/api/uploads/presign" => {
            let request: Reservation = serde_json::from_slice(bytes).ok()?;
            if request.day.contains('-')
                || crate::training_week::web_date(&request.day.replace('/', "-")).is_err()
                || !matches!(
                    request.category.as_str(),
                    "profile" | "progress" | "general" | "integration"
                )
                || request.filename.len() > 512
                || request.slug.len() > 512
                || !request
                    .slug
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return None;
            }
            ("reserve", serde_json::to_value(request).ok()?)
        }
        "/api/uploads/complete" => {
            let request: Claim = serde_json::from_slice(bytes).ok()?;
            if request.etag.as_ref().is_some_and(|s| s.len() > 256) {
                return None;
            }
            ("claim", serde_json::to_value(request).ok()?)
        }
        _ => return None,
    };
    if data != serde_json::from_slice::<Value>(bytes).ok()?
        || !(1..=10485760).contains(&data["sizeBytes"].as_u64()?)
        || !matches!(
            data["contentType"].as_str()?,
            "image/jpeg" | "image/png" | "image/webp" | "image/gif"
        )
    {
        return None;
    }
    let id = parse_uuid(data.as_object_mut()?.remove("id")?.as_str()?)?;
    Some((id, action, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn claim_is_not_a_reservation_or_a_visibility_change() {
        let mut input = json!({"id":"01234567-89ab-4cde-8f01-234567890abc","contentType":"image/gif","sizeBytes":1,"etag":null});
        let claim = |v: &Value| command("/api/uploads/complete", v.to_string().as_bytes());
        assert_eq!(claim(&input).unwrap().1, "claim");
        assert!(command("/api/uploads/presign", input.to_string().as_bytes()).is_none());
        input["isPublic"] = json!(true);
        assert!(claim(&input).is_none());
        input.as_object_mut().unwrap().remove("isPublic");
        input["sizeBytes"] = json!(10485761);
        assert!(claim(&input).is_none());
    }
}
