//! The place of an account, and what the website and the app show of its weather.
use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Value, json};

/// Where somebody lives, in tenths of a degree. Nobody gets a closer one.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct Spot {
    pub lat: i32,
    pub lon: i32,
}

/// A place where somebody lives now.
pub(crate) struct Home {
    pub spot: Spot,
    pub yesterday: NaiveDate,
    /// The last reading of yesterday is missing and it is time to ask again.
    pub due: bool,
}

/// A degree in tenths, or nothing beyond `max`. A half goes up, as in JavaScript.
pub(crate) fn tenths(degrees: f64, max: f64) -> Option<i32> {
    (degrees.abs() <= max).then(|| (degrees * 10. + 0.5).floor() as i32)
}

/// The place of an account now, and the day from which it counts.
#[derive(Serialize)]
pub struct Place {
    pub(crate) name: String,
    pub(crate) since: NaiveDate,
}

/// The settings of the website.
pub(crate) fn settings(place: Option<Place>, unit: &str) -> Value {
    json!({"location":place,"temperatureUnit":unit})
}

/// The days that the website asked for. `refreshing` says that newer ones are on their way.
pub(crate) fn days(name: Option<String>, unit: &str, days: Value, refreshing: bool) -> Value {
    let place = name.map(|name| json!({"name":name}));
    let mut body = json!({"location":place,"temperatureUnit":unit,"days":days});
    if refreshing {
        body["refreshing"] = json!(true);
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_degree_is_rounded_to_tenths_and_a_half_goes_up() {
        for (degrees, expected) in [
            (59.94, Some(599)),
            (0.25, Some(3)),
            (-0.25, Some(-2)),
            (-90., Some(-900)),
            (90.01, None),
            (f64::NAN, None),
        ] {
            assert_eq!(tenths(degrees, 90.), expected, "{degrees}");
        }
    }

    #[test]
    fn the_place_and_the_unit_can_each_be_missing() {
        assert_eq!(
            settings(None, "c"),
            json!({"location":null,"temperatureUnit":"c"})
        );
        let place = Place {
            name: "London".into(),
            since: NaiveDate::from_ymd_opt(2026, 3, 9).unwrap(),
        };
        assert_eq!(
            settings(Some(place), "f"),
            json!({"location":{"name":"London","since":"2026-03-09"},"temperatureUnit":"f"})
        );
    }

    #[test]
    fn only_days_that_are_still_coming_are_marked() {
        assert_eq!(
            days(None, "c", json!([]), false),
            json!({"location":null,"temperatureUnit":"c","days":[]})
        );
        assert_eq!(
            days(Some("Oslo".into()), "c", json!([]), true),
            json!({"location":{"name":"Oslo"},"temperatureUnit":"c","days":[],"refreshing":true})
        );
    }
}
