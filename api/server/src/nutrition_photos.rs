//! Meal photo commands refer only to registry IDs. The original upload and
//! the processed copy never pass through the private writer.
use crate::parse_uuid;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

fn ids(value: &Value) -> Option<Vec<Uuid>> {
    let ids: Vec<Uuid> = value
        .as_array()?
        .iter()
        .map(|v| parse_uuid(v.as_str()?))
        .collect::<Option<_>>()?;
    (ids.len() <= 20 && ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id))).then_some(ids)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Reservation {
    id: String,
    entry_ids: Vec<String>,
    size_bytes: u32,
    content_type: String,
    day: String,
    bucket: String,
    region: String,
    http_base: String,
    cdn_base: Option<String>,
}

pub(crate) fn reservation(bytes: &[u8]) -> Option<(Uuid, Vec<Uuid>, Value)> {
    let request: Reservation = serde_json::from_slice(bytes).ok()?;
    let mut data = serde_json::to_value(&request).ok()?;
    if data != serde_json::from_slice::<Value>(bytes).ok()?
        || !(1..=10485760).contains(&request.size_bytes)
        || !matches!(
            request.content_type.as_str(),
            "image/jpeg" | "image/png" | "image/webp"
        )
        || request.day.contains('-')
        || crate::training_week::web_date(&request.day.replace('/', "-")).is_err()
        || request.entry_ids.is_empty()
    {
        return None;
    }
    let fields = data.as_object_mut()?;
    fields.remove("id");
    let entries = ids(&fields.remove("entryIds")?)?;
    Some((parse_uuid(&request.id)?, entries, data))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reservations_bind_one_to_twenty_distinct_entries() {
        let request = json!({"id":Uuid::nil(),"entryIds":[Uuid::max()],"sizeBytes":42,"contentType":"image/png","day":"2026/02/28","bucket":"test","region":"west","httpBase":"https://example.test/","cdnBase":null});
        assert!(reservation(request.to_string().as_bytes()).is_some());
        for (key, v) in [
            ("entryIds", json!([])),
            ("entryIds", json!([Uuid::max(), Uuid::max()])),
            ("day", json!("2026/02/29")),
            ("key", json!("foreign")),
            ("contentType", json!("text/plain")),
        ] {
            let mut bad = request.clone();
            bad[key] = v;
            assert!(reservation(bad.to_string().as_bytes()).is_none());
        }
    }

    use super::*;
    use serde_json::json;
}
