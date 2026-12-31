//! The period a statistics page covers, from its query or the account's day.
use std::collections::BTreeMap;

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use kamille_shared::pagination::param;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::reply::{ApiError, invalid};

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

impl<'a> Range<'a> {
    pub async fn read(
        pool: &PgPool,
        user_id: &str,
        params: &'a [(String, String)],
    ) -> Result<Self, Response> {
        let mut issues = Vec::new();
        let interval = param(params, "interval").unwrap_or("week");
        if !matches!(interval, "day" | "week" | "month") {
            issues.push(
                json!({"path": "interval", "message": "interval must be one of day, week, month"}),
            );
        }
        let from = day(params, "from", &mut issues);
        let to = day(params, "to", &mut issues);
        if !issues.is_empty() {
            return Err(invalid(issues));
        }
        let to = match to {
            Some(day) => day,
            None => sqlx::query_scalar::<_, NaiveDate>(
                "SELECT (current_timestamp AT TIME ZONE coalesce((
                     SELECT z.name FROM user_preferences p
                     JOIN pg_timezone_names z ON lower(z.name) = lower(p.preferences ->> 'timezone')
                     WHERE p.user_id = $1 LIMIT 1
                 ), 'UTC'))::date",
            )
            .bind(user_id)
            .persistent(*crate::database::PREPARE)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::mobile(e).into_response())?,
        };
        let range = Self { interval, from, to };
        if let Some(message) = range.error() {
            return Err(invalid(vec![json!({"path": "from", "message": message})]));
        }
        Ok(range)
    }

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

    pub fn response(&self, totals: Value, series: Vec<Value>) -> Response {
        Json(json!({
            "interval": self.interval, "from": self.from, "to": self.to,
            "totals": totals, "series": series,
        }))
        .into_response()
    }
}

// Both v1 media stats routes use the same yearParam and accountToday.
pub async fn stats_year(
    pool: &PgPool,
    user_id: &str,
    params: &[(String, String)],
) -> Result<i32, Response> {
    // URLSearchParams.get takes the first value. An empty year is invalid.
    if let Some((_, raw)) = params.iter().find(|(key, _)| key == "year") {
        let Some(year) = raw
            .parse::<i32>()
            .ok()
            .filter(|year| raw.len() == 4 && (1900..=2100).contains(year))
        else {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({
                    "error": {
                        "code": "invalid_request",
                        "message": "The request is not valid.",
                        "issues": [{"path": "year", "message": "year must be from 1900 to 2100"}]
                    }
                })),
            )
                .into_response());
        };
        Ok(year)
    } else {
        // Missing or unrecognized account zones use the UTC calendar year.
        sqlx::query_scalar::<_, i32>(
            "SELECT extract(year FROM current_timestamp AT TIME ZONE coalesce((
                 SELECT z.name
                   FROM user_preferences p
                   JOIN pg_timezone_names z ON lower(z.name) = lower(p.preferences ->> 'timezone')
                  WHERE p.user_id = $1
                  LIMIT 1
             ), 'UTC'))::int",
        )
        .bind(user_id)
        .persistent(*crate::database::PREPARE)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::mobile(e).into_response())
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
}
