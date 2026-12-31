//! Shared query and keyset cursor rules for the mobile API.
use crate::{ids::parse_uuid, text::js_trim};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::NaiveDateTime;
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;
use uuid::Uuid;

pub fn param<'a>(params: &'a [(String, String)], name: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// How many items one page holds. An unusable `limit` adds an issue.
pub fn limit(params: &[(String, String)], issues: &mut Vec<Value>) -> usize {
    let raw = param(params, "limit").unwrap_or("20");
    if raw.len() <= 3
        && raw.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n @ 1..=100) = raw.parse::<usize>()
    {
        return n;
    }
    issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    0
}

pub fn cursor_issue() -> Value {
    json!({"path":"cursor","message":"cursor must be a nextCursor from this list"})
}

pub fn encode_cursor(list: &str, value: &str, id: &str) -> String {
    URL_SAFE_NO_PAD.encode(json!([list, value, id]).to_string())
}

// query.ts requires canonical JSON and base64url, including the original ID casing.
pub fn decode_text_cursor(list: &str, raw: &str) -> Option<(String, Uuid)> {
    let decoded = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [tag, value, id]: [String; 3] = serde_json::from_slice(&decoded).ok()?;
    if tag != list || value.contains(char::from(0)) || encode_cursor(list, &value, &id) != raw {
        return None;
    }
    Some((value, parse_uuid(&id)?))
}

// isTimestampText checks wall time without applying the optional zone.
pub fn is_timestamp(timestamp: &str) -> bool {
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

pub fn decode_cursor(list: &str, raw: &str) -> Option<(String, Uuid)> {
    let pair = decode_text_cursor(list, raw)?;
    is_timestamp(&pair.0).then_some(pair)
}

// URLSearchParams.get takes the first value. parsePage uses parseInt(raw, 10),
// including a leading plus and trailing non-digits, before applying its cap.
pub fn page_value(params: &[(String, String)], key: &str, fallback: i64, max: i64) -> i64 {
    let Some((_, raw)) = params.iter().find(|(k, _)| k == key) else {
        return fallback;
    };
    let raw = js_trim(raw);
    let mut value = 0;
    for digit in raw
        .strip_prefix('+')
        .unwrap_or(raw)
        .bytes()
        .take_while(u8::is_ascii_digit)
    {
        value = value * 10 + i64::from(digit - b'0');
        if value >= max {
            return max;
        }
    }
    if value == 0 { fallback } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_whole_numbers_from_1_to_100() {
        let read = |values: &[&str]| {
            let params: Vec<_> = values
                .iter()
                .map(|raw| ("limit".to_string(), raw.to_string()))
                .collect();
            // Keep the issues that the caller already has.
            let mut issues = vec![json!("earlier")];
            let n = limit(&params, &mut issues);
            (n, issues.split_off(1))
        };
        for (values, n) in [
            (&[][..], 20),
            (&["1"], 1),
            (&["100"], 100),
            (&["007"], 7),
            (&["5", "bad"], 5),
        ] {
            assert_eq!(read(values), (n, vec![]), "{values:?}");
        }
        let issue = json!({"path": "limit", "message": "limit must be from 1 to 100"});
        for raw in [
            "", "0", "000", "101", "0001", "-1", "+1", "1.5", " 1", "1 ", "bad", "\u{0661}",
        ] {
            assert_eq!(read(&[raw]), (0, vec![issue.clone()]), "{raw:?}");
        }
        assert_eq!(read(&["bad", "5"]), (0, vec![issue]));
    }

    #[test]
    fn the_cursor_issue_keeps_its_text() {
        assert_eq!(
            cursor_issue().to_string(),
            r#"{"message":"cursor must be a nextCursor from this list","path":"cursor"}"#
        );
    }

    #[test]
    fn page_values_match_decimal_prefixes_defaults_and_caps() {
        let param = |raw: &str| ("limit".to_string(), raw.to_string());
        let limit = |params: &[_]| page_value(params, "limit", 20, 100);
        assert_eq!(limit(&[]), 20);
        assert_eq!(limit(&[param("\u{feff} +003.5"), param("1")]), 3);
        assert_eq!(limit(&[param("99999999999999999999")]), 100);
        for raw in ["", "-1", "0x10", "\u{85}1", "+", "bad"] {
            assert_eq!(limit(&[param(raw)]), 20);
        }
    }
}
