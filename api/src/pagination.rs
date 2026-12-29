//! Shared query and keyset cursor rules for the mobile API.
use crate::parse_uuid;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::NaiveDateTime;
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;
use uuid::Uuid;

pub(crate) fn param<'a>(params: &'a [(String, String)], name: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

pub(crate) fn invalid(issues: Vec<Value>) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({"error": {
            "code": "invalid_request",
            "message": "The request is not valid.",
            "issues": issues,
        }})),
    )
        .into_response()
}

pub(crate) fn encode_cursor(list: &str, value: &str, id: &str) -> String {
    URL_SAFE_NO_PAD.encode(json!([list, value, id]).to_string())
}

// query.ts requires canonical JSON and base64url, including the original ID casing.
pub(crate) fn decode_text_cursor(list: &str, raw: &str) -> Option<(String, Uuid)> {
    let decoded = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [tag, value, id]: [String; 3] = serde_json::from_slice(&decoded).ok()?;
    if tag != list || value.contains(char::from(0)) || encode_cursor(list, &value, &id) != raw {
        return None;
    }
    Some((value, parse_uuid(&id)?))
}

// isTimestampText checks wall time without applying the optional zone.
pub(crate) fn is_timestamp(timestamp: &str) -> bool {
    static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^[0-9]{4}-[0-9]{2}-[0-9]{2}[ T][0-9]{2}:[0-9]{2}:[0-5][0-9]",
            r"(\.[0-9]{1,6})?(Z|[+-][0-9]{2}(:?[0-9]{2})?)?$"
        ))
        .unwrap()
    });
    !timestamp.starts_with("0000")
        && TIMESTAMP.is_match(timestamp)
        && NaiveDateTime::parse_from_str(&timestamp[..19].replace('T', " "), "%Y-%m-%d %H:%M:%S")
            .is_ok()
}

pub(crate) fn decode_cursor(list: &str, raw: &str) -> Option<(String, Uuid)> {
    let pair = decode_text_cursor(list, raw)?;
    is_timestamp(&pair.0).then_some(pair)
}
