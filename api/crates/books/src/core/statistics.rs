//! The shelf and the reading history in numbers.
use chrono::NaiveDate;
use kamille_shared::stats_period::{Range, Ratings};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// How many books have each status. These five keys are shelf status names, including the
/// underscores.
#[derive(Serialize)]
pub(crate) struct Counts {
    pub reading: i32,
    pub want_to_read: i32,
    pub read: i32,
    pub paused: i32,
    pub did_not_finish: i32,
}

/// What somebody read in a year.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Year {
    pub year: i32,
    pub finished_count: i64,
    pub started_count: i64,
    pub page_count: i64,
    pub average_rating: Option<f64>,
    /// On the shelf as it is now, whatever the year.
    pub reading_count: i64,
}
impl Year {
    /// Match averageOf in area-series.ts, including its floating-point rounding.
    pub(crate) fn rounded(mut self) -> Self {
        self.average_rating = self.average_rating.map(|v| (v * 100.0).round() / 100.0);
        self
    }
}

/// Books that were started in a period, and those that somebody reads now. Starts are
/// independent of finishes, and the shelf of the period.
pub struct Begun {
    pub started: i64,
    pub reading: i64,
}
/// A book that was finished. Read again, it counts again.
pub struct Finish {
    pub on: NaiveDate,
    pub pages: Option<i32>,
    pub rating: Option<f64>,
}
/// Everything that was finished in one interval of a chart.
pub(crate) struct Interval {
    pub date: NaiveDate,
    pub finished: i64,
    pub pages: i64,
    pub stars: f64,
    pub rated: i64,
}

/// The chart of the app.
pub(crate) fn chart(range: &Range<'_>, begun: &Begun, intervals: Vec<Interval>) -> Value {
    let mut buckets = BTreeMap::new();
    let (mut finished, mut pages) = (0_i64, 0_i64);
    let mut ratings = Ratings::default();
    for row in intervals {
        finished += row.finished;
        pages += row.pages;
        ratings.sum += row.stars;
        ratings.count += row.rated;
        buckets.insert(row.date, (row.finished, row.pages));
    }
    let series = range
        .dates(&buckets)
        .into_iter()
        .map(|date| {
            let (count, pages) = buckets.get(&date).copied().unwrap_or_default();
            json!({"date": date, "finishedCount": count, "pageCount": pages})
        })
        .collect();
    range.body(
        json!({
            "finishedCount": finished, "startedCount": begun.started, "pageCount": pages,
            "averageRating": ratings.average(), "readingCount": begun.reading,
        }),
        series,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_average_has_two_decimals_at_most() {
        for (average, shown) in [
            (Some(11.0 / 3.0), Some(3.67)),
            (Some(4.5), Some(4.5)),
            (None, None),
        ] {
            let year = Year {
                year: 2026,
                finished_count: 3,
                started_count: 0,
                page_count: 0,
                average_rating: average,
                reading_count: 0,
            };
            assert_eq!(year.rounded().average_rating, shown);
        }
    }
}
