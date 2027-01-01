//! Times as the cache and the clients write them.
use chrono::{DateTime, Utc};
use serde_json::Value;

pub(crate) const DAY: i64 = 86_400_000;
/// When a play was, and its track. A cursor without a track is from before they
/// had one, and means everything at that time.
pub(crate) type Position<'a> = (DateTime<Utc>, Option<&'a str>);

pub(crate) fn now() -> i64 {
    Utc::now().timestamp_millis()
}
pub(crate) fn expiry(v: &Value) -> i64 {
    v["expiresAt"].as_i64().unwrap_or(0)
}
pub(crate) fn cursor(value: &str) -> Option<Position<'_>> {
    static ISO: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-5][0-9](\.[0-9]+)?Z$")
            .unwrap()
    });
    let (time, track) = match value.split_once('_') {
        None => (value, None),
        Some((t, id)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            (t, Some(id))
        }
        _ => return None,
    };
    if !ISO.is_match(time) {
        return None;
    }
    let ms = DateTime::parse_from_rfc3339(time).ok()?.timestamp_millis();
    Some((DateTime::<Utc>::from_timestamp_millis(ms)?, track))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plays_cursor_preserves_ties_and_legacy_time_only() {
        let stamp = "2024-02-29T23:59:59.1234567Z";
        let (date, track) = cursor(stamp).unwrap();
        assert_eq!(date.timestamp_subsec_micros(), 123000);
        assert_eq!(track, None);
        assert_eq!(cursor(&format!("{stamp}_A123")).unwrap().1, Some("A123"));
        for bad in [
            "2025-02-29T12:00:00Z",
            "2025-01-01T00:00:60Z",
            "2025-01-01T00:00:00+02:00",
            "2025-01-01T00:00:00Z_bad_id",
        ] {
            assert!(cursor(bad).is_none());
        }
    }
}
