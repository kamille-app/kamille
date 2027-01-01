//! The period a statistics page covers, from its query and the account's day.
use crate::pagination::param;
use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A period as the query has it. Without an end it ends today.
#[derive(Debug, PartialEq)]
pub struct Asked<'a> {
    interval: &'a str,
    from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

pub struct Range<'a> {
    pub interval: &'a str,
    pub from: Option<NaiveDate>,
    pub to: NaiveDate,
}

fn day(params: &[(String, String)], name: &str, issues: &mut Vec<Value>) -> Option<NaiveDate> {
    let raw = param(params, name)?;
    let parsed = raw
        .parse::<NaiveDate>()
        .ok()
        .filter(|date| ("1900-01-01"..="2100-12-31").contains(&raw) && date.to_string() == raw);
    if parsed.is_none() {
        issues.push(json!({
            "path": name,
            "message": format!("{name} must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31")
        }));
    }
    parsed
}

impl<'a> Asked<'a> {
    /// What the query asks for, or what is wrong with it.
    pub fn parse(params: &'a [(String, String)]) -> Result<Self, Vec<Value>> {
        let mut issues = Vec::new();
        let interval = param(params, "interval").unwrap_or("week");
        if !matches!(interval, "day" | "week" | "month") {
            issues.push(
                json!({"path": "interval", "message": "interval must be one of day, week, month"}),
            );
        }
        let from = day(params, "from", &mut issues);
        let to = day(params, "to", &mut issues);
        if issues.is_empty() {
            Ok(Self { interval, from, to })
        } else {
            Err(issues)
        }
    }

    /// The period up to `end`, or what is wrong with it.
    pub fn until(self, end: NaiveDate) -> Result<Range<'a>, Vec<Value>> {
        let Self { interval, from, .. } = self;
        let to = end;
        let range = Range { interval, from, to };
        match range.error() {
            Some(message) => Err(vec![json!({"path": "from", "message": message})]),
            None => Ok(range),
        }
    }
}

impl Range<'_> {
    fn error(&self) -> Option<&'static str> {
        if self.from.is_some_and(|from| from > self.to) {
            return Some("from must not be after to");
        }
        if self.interval == "day"
            && self
                .from
                .is_none_or(|from| (self.to - from).num_days() >= 366)
        {
            return Some("from must be at most 366 days back with interval=day");
        }
        None
    }

    pub fn start(&self) -> NaiveDate {
        self.from
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(1900, 1, 1).unwrap())
    }

    pub fn align(&self, date: NaiveDate) -> NaiveDate {
        match self.interval {
            "month" => date.with_day(1).unwrap(),
            "week" => date.week(Weekday::Mon).first_day(),
            _ => date,
        }
    }

    // week-series.ts keeps the most recent 1,400 buckets. For an open start,
    // omit leading zeros and return [] if even the last activity fell off.
    pub fn dates<T>(&self, buckets: &BTreeMap<NaiveDate, T>) -> Vec<NaiveDate> {
        let first_point = buckets.keys().next().copied();
        let Some(first) = self.from.or(first_point) else {
            return vec![];
        };
        let first = self.align(first);
        let mut date = self.align(self.to);
        let mut dates = Vec::new();
        while date >= first && dates.len() < 1400 {
            dates.push(date);
            date = match self.interval {
                "month" => date - Months::new(1),
                "week" => date - Days::new(7),
                _ => date - Days::new(1),
            };
        }
        if self.from.is_none() && buckets.keys().next_back() < dates.last() {
            return vec![];
        }
        dates.reverse();
        dates
    }

    /// The answer of a statistics route.
    pub fn body(&self, totals: Value, series: Vec<Value>) -> Value {
        json!({
            "interval": self.interval, "from": self.from, "to": self.to,
            "totals": totals, "series": series,
        })
    }
}

/// The stars given in a period.
#[derive(Default)]
pub struct Ratings {
    pub sum: f64,
    pub count: i64,
}

impl Ratings {
    pub fn average(&self) -> Option<f64> {
        (self.count > 0).then(|| (self.sum / self.count as f64 * 100.0).round() / 100.0)
    }
}

/// The year in the query, if it has one, or what is wrong with it.
pub fn year(params: &[(String, String)]) -> Result<Option<i32>, Vec<Value>> {
    // URLSearchParams.get takes the first value. An empty year is invalid.
    let Some(raw) = param(params, "year") else {
        return Ok(None);
    };
    let year = raw.parse::<i32>().ok();
    match year.filter(|year| raw.len() == 4 && (1900..=2100).contains(year)) {
        Some(year) => Ok(Some(year)),
        None => Err(vec![
            json!({"path": "year", "message": "year must be from 1900 to 2100"}),
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn days_require_canonical_dates_and_a_bounded_inclusive_range() {
        let mut issues = vec![];
        for raw in ["1899-12-31", "2025-02-29", "2026-2-03", "2101-01-01", ""] {
            assert_eq!(
                day(&[("from".into(), raw.into())], "from", &mut issues),
                None
            );
        }
        assert_eq!(issues.len(), 5);
        let mut range = Range {
            interval: "day",
            from: None,
            to: date("2024-12-31"),
        };
        assert!(range.error().is_some());
        range.from = Some(date("2024-01-01"));
        assert_eq!(range.error(), None);
        assert_eq!(range.dates(&BTreeMap::<_, ()>::new()).len(), 366);
        range.from = Some(date("2023-12-31"));
        assert!(range.error().is_some());
        range.from = Some(date("2025-01-01"));
        assert_eq!(range.error(), Some("from must not be after to"));
    }

    #[test]
    fn partial_buckets_are_aligned_and_empty_intervals_are_filled() {
        let mut range = Range {
            interval: "week",
            from: Some(date("2026-02-01")),
            to: date("2026-02-09"),
        };
        let empty = BTreeMap::<_, ()>::new();
        assert_eq!(
            range.dates(&empty),
            ["2026-01-26", "2026-02-02", "2026-02-09"].map(date)
        );
        range.interval = "month";
        range.from = Some(date("2025-12-31"));
        assert_eq!(
            range.dates(&empty),
            ["2025-12-01", "2026-01-01", "2026-02-01"].map(date)
        );
        range.from = None;
        assert!(range.dates(&empty).is_empty());
        let mut buckets = BTreeMap::from([(date("1900-01-01"), ())]);
        assert!(range.dates(&buckets).is_empty());
        buckets.insert(date("2026-02-01"), ());
        let retained = range.dates(&buckets);
        assert_eq!(retained.len(), 1400);
        assert_eq!(retained.last(), Some(&date("2026-02-01")));
    }

    #[test]
    fn a_period_without_an_end_needs_the_day_of_the_account() {
        let query = |pairs: &[(&str, &str)]| {
            let pair = |(name, value): &(&str, &str)| (name.to_string(), value.to_string());
            pairs.iter().map(pair).collect::<Vec<_>>()
        };
        let params = query(&[("interval", "day"), ("from", "2026-01-01")]);
        let asked = Asked::parse(&params).unwrap();
        assert_eq!(asked.to, None);
        let range = asked.until(date("2026-01-31")).ok().unwrap();
        assert_eq!((range.interval, range.to), ("day", date("2026-01-31")));
        let late = Asked::parse(&params).unwrap().until(date("2025-12-31"));
        assert_eq!(late.err().unwrap()[0]["path"], "from");
        let params = query(&[("interval", "year"), ("from", "x"), ("to", "y")]);
        let issues = Asked::parse(&params).unwrap_err();
        let paths: Vec<_> = issues.iter().map(|issue| &issue["path"]).collect();
        assert_eq!(paths, ["interval", "from", "to"]);

        assert_eq!(year(&params), Ok(None));
        assert_eq!(
            year(&query(&[("year", "2024"), ("year", "x")])),
            Ok(Some(2024))
        );
        for bad in ["", "1899", "2101", "+200", "02024"] {
            assert!(year(&query(&[("year", bad)])).is_err(), "{bad}");
        }
    }
}
