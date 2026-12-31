//! Calendar dates, timestamps and time zone names in requests and replies.
use crate::pagination::is_timestamp;
use chrono::{Datelike, NaiveDate, NaiveDateTime, SecondsFormat, Timelike};

pub fn web_date(raw: &str) -> Result<NaiveDate, &'static str> {
    if raw.len() != 10
        || !raw.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
    {
        return Err("Week must be YYYY-MM-DD");
    }
    raw.parse::<NaiveDate>()
        .ok()
        .filter(|d| d.year() >= 100)
        .ok_or("Week must be a real calendar date")
}

// Match calendarParam: take the first value and require a real, zero-padded
// date. Date.UTC interprets years 00–99 as 1900–1999, so they fail its check.
pub fn calendar_date(params: &[(String, String)]) -> Option<NaiveDate> {
    let (_, raw) = params.iter().find(|(key, _)| key == "date")?;
    if raw.len() != 10 || raw.starts_with("00") {
        return None;
    }
    let date = raw.parse::<NaiveDate>().ok()?;
    (date.to_string() == *raw).then_some(date)
}

pub fn time_filter(raw: &str) -> Option<NaiveDateTime> {
    if !raw.contains('T') || !raw.ends_with('Z') || !is_timestamp(raw) {
        return None;
    }
    let time = NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.fZ").ok()?;
    // Date in the client contract truncates microseconds to milliseconds.
    time.with_nanosecond(time.nanosecond() / 1_000_000 * 1_000_000)
}

pub fn iso(at: NaiveDateTime) -> String {
    at.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn zone_shape(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_+-/".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_dates_use_the_first_parameter_and_match_js_years() {
        assert_eq!(calendar_date(&[]), None);
        let parse = |date: &str| {
            calendar_date(&[
                ("date".into(), date.into()),
                ("date".into(), "2000-01-01".into()),
            ])
        };
        for raw in ["0100-01-01", "2000-02-29", "9999-12-31"] {
            assert_eq!(parse(raw).unwrap().to_string(), raw);
        }
        for raw in [
            "",
            "0099-01-01",
            "1900-02-29",
            "2026-2-03",
            "2026- 1-01",
            "2026-12-31T00:00:00Z",
        ] {
            assert_eq!(parse(raw), None);
        }
    }
}
