//! Shared validation for private Goodreads and Letterboxd reservations.
use crate::training_week::web_date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Upload {
    id: String,
    size_bytes: u32,
    day: String,
    bucket: String,
    region: String,
    http_base: String,
    cdn_base: Option<String>,
}

pub(crate) fn upload(bytes: &[u8]) -> Option<Value> {
    let input: Upload = serde_json::from_slice(bytes).ok()?;
    if !(1..=10_485_760).contains(&input.size_bytes)
        || input.day.contains('-')
        || web_date(&input.day.replace('/', "-")).is_err()
    {
        return None;
    }
    serde_json::to_value(input).ok()
}
