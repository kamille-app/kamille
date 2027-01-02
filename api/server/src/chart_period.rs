//! Task completions and workouts are UTC instants. Apply the inclusive
//! filters before converting them to the viewer's calendar for the charts.
use std::collections::BTreeMap;

use axum::response::Response;
use chrono::{NaiveDate, NaiveDateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ApiError, User,
    database::PREPARE,
    iso,
    pagination::{invalid, param},
    stats_period::Range,
    time_filter,
};

pub(crate) struct Period<'a> {
    pub(crate) from: NaiveDateTime,
    pub(crate) to: NaiveDateTime,
    pub(crate) zone: String,
    pub(crate) calendar: Range<'a>,
    /// The start and the zone as the app named them.
    asked: Option<NaiveDateTime>,
    wire: String,
}

impl Period<'_> {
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

    /// Say in the answer which period it is for.
    pub(crate) fn name(&self, body: &mut Value) {
        body["from"] = json!(self.asked.map(iso));
        body["to"] = json!(iso(self.to));
        body["interval"] = json!(self.calendar.interval);
        body["timeZone"] = json!(self.wire);
    }
}

/// Read the period from the parameters, or answer what is wrong with them. `issues` are those
/// of the parameters before it, and `later` is one that comes before the zone. With `ordered`
/// the start must not be after the end.
pub(crate) async fn read<'a>(
    pool: &PgPool,
    user: &User,
    params: &'a [(String, String)],
    mut issues: Vec<Value>,
    later: Option<Value>,
    ordered: bool,
) -> Result<Result<Period<'a>, Response>, ApiError> {
    let interval = param(params, "interval").unwrap_or("week");
    if !matches!(interval, "day" | "week" | "month") {
        issues
            .push(json!({"path":"interval","message":"interval must be one of day, week, month"}));
    }
    let mut time = |name: &str| {
        let raw = param(params, name)?;
        let at = time_filter(raw);
        if at.is_none() {
            issues.push(json!({"path":name,"message":format!("{name} must be a UTC time such as 2026-12-01T00:00:00.000Z")}));
        }
        at
    };
    let from = time("from");
    let to = time("to").unwrap_or_else(|| {
        // JavaScript dates have millisecond precision, including a default end.
        let now = Utc::now();
        chrono::DateTime::from_timestamp_millis(now.timestamp_millis())
            .unwrap()
            .naive_utc()
    });
    issues.extend(later);

    let Some((wire, zone)) = crate::mobile_zone(pool, &user.id, param(params, "timeZone"))
        .await
        .map_err(ApiError::mobile)?
    else {
        issues.push(
            json!({"path":"timeZone","message":"timeZone must be a name such as Europe/Oslo"}),
        );
        return Ok(Err(invalid(issues)));
    };
    if !issues.is_empty() {
        return Ok(Err(invalid(issues)));
    }
    if ordered && from.is_some_and(|f| f > to) {
        return Ok(Err(invalid(vec![
            json!({"path":"from","message":"from must not be after to"}),
        ])));
    }
    let start = from.unwrap_or_else(|| {
        NaiveDate::from_ymd_opt(1900, 1, 1)
            .unwrap()
            .and_time(chrono::NaiveTime::MIN)
    });
    let (first, last) = sqlx::query_as::<_, (Option<NaiveDate>, NaiveDate)>(
        "SELECT (($1::timestamp AT TIME ZONE 'UTC') AT TIME ZONE $3)::date,
                (($2::timestamp AT TIME ZONE 'UTC') AT TIME ZONE $3)::date",
    )
    .bind(from)
    .bind(to)
    .bind(&zone)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(Ok(Period {
        from: start,
        to,
        zone,
        calendar: Range {
            from: first,
            to: last,
            interval,
        },
        asked: from,
        wire,
    }))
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
