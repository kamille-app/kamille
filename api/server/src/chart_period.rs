//! The period of the app's charts of tasks and of workouts. Both are UTC instants. Apply the
//! inclusive filters before converting them to the viewer's calendar for the charts.
use std::collections::BTreeMap;

use axum::response::{IntoResponse, Response};
use chrono::{NaiveDate, NaiveDateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ApiError,
    database::PREPARE,
    iso,
    pagination::{invalid, param},
    stats_period::Range,
    time_filter,
};

/// Why there is no chart.
pub(crate) struct Refused(Response);

impl From<ApiError> for Refused {
    fn from(error: ApiError) -> Self {
        Self(error.into_response())
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        self.0
    }
}

pub(crate) struct Period<'a> {
    /// The beginning of 1900 if none was asked for.
    pub(crate) from: NaiveDateTime,
    pub(crate) to: NaiveDateTime,
    pub(crate) zone: String,
    pub(crate) calendar: Range<'a>,
    /// For the answer: the start and the zone as they were asked for.
    asked: Option<NaiveDateTime>,
    wire: String,
}

impl<'a> Period<'a> {
    /// The period that these parameters ask for. `others` are problems with a parameter that
    /// comes before all of these, and with one between the times and the zone.
    pub(crate) async fn read(
        pool: &PgPool,
        user: &str,
        params: &'a [(String, String)],
        others: [Option<Value>; 2],
    ) -> Result<Self, Refused> {
        let [before, between] = others;
        let mut issues = Vec::from_iter(before);
        let interval = param(params, "interval").unwrap_or("week");
        if !matches!(interval, "day" | "week" | "month") {
            issues.push(
                json!({"path":"interval","message":"interval must be one of day, week, month"}),
            );
        }
        let mut time = |name: &str| {
            let raw = param(params, name)?;
            let at = time_filter(raw);
            if at.is_none() {
                issues.push(json!({"path":name,"message":format!("{name} must be a UTC time such as 2026-12-01T00:00:00.000Z")}));
            }
            at
        };
        let asked = time("from");
        let to = time("to").unwrap_or_else(|| {
            // JavaScript dates have millisecond precision, including a default end.
            let now = Utc::now();
            chrono::DateTime::from_timestamp_millis(now.timestamp_millis())
                .unwrap()
                .naive_utc()
        });
        issues.extend(between);
        let zone = crate::mobile_zone(pool, user, param(params, "timeZone"))
            .await
            .map_err(ApiError::mobile)?;
        let Some((wire, zone)) = zone else {
            issues.push(
                json!({"path":"timeZone","message":"timeZone must be a name such as Europe/Oslo"}),
            );
            return Err(Refused(invalid(issues)));
        };
        if !issues.is_empty() {
            return Err(Refused(invalid(issues)));
        }
        let (first, last) = sqlx::query_as::<_, (Option<NaiveDate>, NaiveDate)>(
            "SELECT (($1::timestamp AT TIME ZONE 'UTC') AT TIME ZONE $3)::date,
                    (($2::timestamp AT TIME ZONE 'UTC') AT TIME ZONE $3)::date",
        )
        .bind(asked)
        .bind(to)
        .bind(&zone)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(ApiError::mobile)?;
        Ok(Self {
            from: asked.unwrap_or_else(|| {
                NaiveDate::from_ymd_opt(1900, 1, 1)
                    .unwrap()
                    .and_time(chrono::NaiveTime::MIN)
            }),
            to,
            zone,
            calendar: Range {
                from: first,
                to: last,
                interval,
            },
            asked,
            wire,
        })
    }

    /// The chart of tasks takes no start after the end. That of workouts is empty then.
    pub(crate) fn in_order(&self) -> Result<(), Refused> {
        if self.asked.is_none_or(|from| from <= self.to) {
            return Ok(());
        }
        Err(Refused(invalid(vec![
            json!({"path":"from","message":"from must not be after to"}),
        ])))
    }

    /// The answer, with the period that it is for.
    pub(crate) fn label(&self, mut body: Value) -> Value {
        body["from"] = json!(self.asked.map(iso));
        body["to"] = json!(iso(self.to));
        body["interval"] = json!(self.calendar.interval);
        body["timeZone"] = json!(self.wire);
        body
    }

    pub(crate) fn dates<T>(&self, buckets: &BTreeMap<NaiveDate, T>) -> Vec<NaiveDate> {
        // Unlike reading charts, a point older than the 1,400-bucket cap
        // still starts the chart, even when all retained buckets are zero.
        Range {
            from: self
                .calendar
                .from
                .or_else(|| buckets.keys().next().copied()),
            ..self.calendar
        }
        .dates(buckets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_workouts_start_a_chart_even_when_they_fall_off_the_end() {
        let start = time_filter("1900-01-01T00:00:00Z").unwrap();
        let end = time_filter("2026-03-01T00:00:00Z").unwrap();
        let period = Period {
            from: start,
            to: end,
            zone: "UTC".into(),
            calendar: Range {
                interval: "day",
                from: None,
                to: end.date(),
            },
            asked: None,
            wire: "UTC".into(),
        };
        assert!(period.dates(&BTreeMap::<_, i64>::new()).is_empty());
        let dates = period.dates(&BTreeMap::from([(start.date(), 1)]));
        assert_eq!(dates.len(), 1400);
        assert_eq!(dates.last(), Some(&end.date()));
    }
}
