//! What was watched in a year or in a period, and the form of the answers.
use chrono::NaiveDate;
use kamille_shared::{
    stats_period::{Range, Ratings},
    text::query_number,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The year in the query of the website, or this one. Else what is wrong with it.
pub(crate) fn stats_year(
    params: &[(String, String)],
    this_year: i32,
) -> Result<i32, Vec<&'static str>> {
    let Some((_, raw)) = params
        .iter()
        .find(|(key, _)| key == "year")
        .filter(|(_, raw)| !raw.is_empty())
    else {
        return Ok(this_year);
    };
    let year = query_number(raw);
    if !year.is_finite() {
        return Err(vec!["must be a number"]);
    }
    let mut errors = Vec::new();
    if year.fract() != 0.0 {
        errors.push("must be an integer");
    }
    if year < 1.0 {
        errors.push("must be at least 1");
    } else if year > 3000.0 {
        errors.push("must be at most 3000");
    }
    if errors.is_empty() {
        Ok(year as i32)
    } else {
        Err(errors)
    }
}

/// What an account watched in a year, and its shelf as it is now.
pub struct Totals {
    pub(crate) films_watched: i64,
    pub(crate) episodes_watched: i64,
    pub(crate) minutes_watched: i64,
    pub(crate) distribution: BTreeMap<i16, i64>,
    pub(crate) status_counts: BTreeMap<String, i64>,
}

impl Totals {
    pub(crate) fn rating_summary(&self) -> (i64, Option<f64>) {
        let count: i64 = self.distribution.values().sum();
        let sum: i64 = self
            .distribution
            .iter()
            .map(|(&rating, n)| i64::from(rating) * n)
            .sum();
        (
            count,
            (count != 0).then(|| (sum as f64 / count as f64 * 100.0).round() / 100.0),
        )
    }

    /// As the website and the assistants get it.
    pub fn response(mut self, year: i32) -> Value {
        for rating in 1..=10 {
            self.distribution.entry(rating).or_default();
        }
        for status in [
            "watchlist",
            "watched",
            "watching",
            "finished",
            "paused",
            "dropped",
        ] {
            self.status_counts.entry(status.to_owned()).or_default();
        }
        let (count, average) = self.rating_summary();
        let round = |value: f64| (value * 100.0).round() / 100.0;
        json!({
            "year": year,
            "filmsWatched": self.films_watched,
            "minutesWatched": self.minutes_watched,
            "hoursWatched": round(self.minutes_watched as f64 / 60.0),
            "averageRating": average,
            "ratingCount": count,
            "distribution": self.distribution,
            "statusCounts": self.status_counts,
        })
    }

    /// As the app gets it.
    pub(crate) fn stars(&self, year: i32) -> Stats {
        let (rating_count, average) = self.rating_summary();
        // The web mean is rounded on the 1–10 scale first. v1 then converts it to stars.
        Stats {
            year,
            movie_count: self.films_watched,
            episode_count: self.episodes_watched,
            watched_minutes: self.minutes_watched,
            average_rating: average.map(|v| (v / 2.0 * 100.0).round() / 100.0),
            rating_count,
            ratings: (1..=10)
                .map(|rating| Bucket {
                    rating: f64::from(rating) / 2.0,
                    count: self.distribution.get(&rating).copied().unwrap_or(0),
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Bucket {
    rating: f64,
    count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Stats {
    year: i32,
    movie_count: i64,
    episode_count: i64,
    watched_minutes: i64,
    average_rating: Option<f64>,
    rating_count: i64,
    ratings: Vec<Bucket>,
}

/// One watch of a day.
pub struct Watch {
    pub date: NaiveDate,
    /// `movie`, `episode`, or `tv` for the log of a whole show or season, which has no minutes of
    /// its own.
    pub kind: String,
    pub minutes: Option<i32>,
    /// From 1 to 10.
    pub rating: Option<i16>,
    pub rewatch: bool,
}

/// What an account watched in one day, week or month.
pub(crate) struct Watches {
    pub date: NaiveDate,
    pub movies: i64,
    pub episodes: i64,
    pub minutes: i64,
    pub rewatches: i64,
    pub stars: f64,
    pub rated: i64,
}

/// The chart of the app.
pub(crate) fn chart(range: &Range<'_>, rows: Vec<Watches>) -> Value {
    let mut buckets = BTreeMap::new();
    let (mut movies, mut episodes, mut rewatches) = (0_i64, 0_i64, 0_i64);
    let mut ratings = Ratings::default();
    for row in rows {
        movies += row.movies;
        episodes += row.episodes;
        rewatches += row.rewatches;
        ratings.sum += row.stars;
        ratings.count += row.rated;
        if row.movies + row.episodes > 0 {
            buckets.insert(row.date, (row.movies, row.episodes, row.minutes));
        }
    }
    // Integer minutes survive the reference's round-to-hundredths of an hour
    // and back. Only retained buckets contribute to the displayed total.
    let mut watched_minutes = 0_i64;
    let series = range
        .dates(&buckets)
        .into_iter()
        .map(|date| {
            let (movies, episodes, minutes) = buckets.get(&date).copied().unwrap_or_default();
            watched_minutes += minutes;
            json!({
                "date": date, "movieCount": movies, "episodeCount": episodes,
                "watchedMinutes": minutes,
            })
        })
        .collect();
    range.body(
        json!({
            "movieCount": movies, "episodeCount": episodes, "watchedMinutes": watched_minutes,
            "averageRating": ratings.average(), "rewatchCount": rewatches,
        }),
        series,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn show_logs_only_affect_ratings_and_old_movies_only_affect_totals() {
        let range = Range {
            interval: "week",
            from: None,
            to: date("2026-02-09"),
        };
        let body = chart(
            &range,
            vec![
                Watches {
                    date: date("1900-01-01"),
                    movies: 1,
                    episodes: 0,
                    minutes: 91,
                    rewatches: 1,
                    stars: 5.0,
                    rated: 1,
                },
                Watches {
                    date: date("2026-02-09"),
                    movies: 0,
                    episodes: 0,
                    minutes: 0,
                    rewatches: 0,
                    stars: 8.0,
                    rated: 2,
                },
            ],
        );
        assert_eq!(body["series"], json!([]));
        assert_eq!(
            body["totals"],
            json!({
                "movieCount": 1, "episodeCount": 0, "watchedMinutes": 0,
                "averageRating": 4.33, "rewatchCount": 1
            })
        );
    }
}
