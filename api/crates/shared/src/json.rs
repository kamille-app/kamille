//! Reading stored JSON documents and writing their times.
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;

/// Stored data that does not have the expected form.
#[derive(Debug)]
pub struct Malformed;

/// The items of an array. Anything else has none.
pub fn rows(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Milliseconds since 1970 as UTC text, or nothing when chrono cannot hold the
/// date.
pub fn iso_millis(ms: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|at| at.to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// A whole number, also one that is written with a fraction of zero.
pub fn integer(v: &Value) -> Option<i64> {
    v.as_f64()
        .filter(|f| f.fract() == 0. && f.abs() <= 9_007_199_254_740_991.)
        .map(|f| f as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_arrays_have_rows() {
        let list = json!([1, null, {"id": 2}]);
        assert_eq!(rows(&list), [json!(1), Value::Null, json!({"id": 2})]);
        for none in [
            json!([]),
            Value::Null,
            json!(true),
            json!(3),
            json!("[1]"),
            json!({"0": 1, "length": 1}),
            json!({})["missing"].clone(),
        ] {
            assert!(rows(&none).is_empty(), "{none}");
        }
    }

    #[test]
    fn milliseconds_keep_three_decimals_and_end_in_z() {
        for (ms, text) in [
            (0, "1970-01-01T00:00:00.000Z"),
            (-1, "1969-12-31T23:59:59.999Z"),
            (1_709_251_199_120, "2024-02-29T23:59:59.120Z"),
            (253_402_300_799_999, "9999-12-31T23:59:59.999Z"),
            // chrono signs years that need more than four digits.
            (253_402_300_800_000, "+10000-01-01T00:00:00.000Z"),
        ] {
            assert_eq!(iso_millis(ms).as_deref(), Some(text));
        }
        for ms in [i64::MIN, i64::MAX] {
            assert_eq!(iso_millis(ms), None);
        }
    }
}
