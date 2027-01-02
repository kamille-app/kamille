//! What the website and the app both read out of the workouts and naps of a WHOOP day, which
//! are stored as WHOOP sent them.
use chrono::{DateTime, NaiveDate};
use kamille_shared::dates::iso;
use serde_json::Value;

pub(crate) fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|v| !v.is_empty())
}

/// A time, or a day without one, which begins at midnight.
pub(crate) fn utc(stamp: &str) -> Option<String> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|t| iso(t.naive_utc()))
        .or_else(|| {
            let date = stamp.parse::<NaiveDate>().ok()?.and_hms_opt(0, 0, 0)?;
            Some(iso(date))
        })
}

/// Whether the app lists this workout: only one that says when it began.
pub(crate) fn listed(workout: &Value) -> bool {
    text(&workout["start"]).is_some_and(|start| utc(start).is_some())
}
