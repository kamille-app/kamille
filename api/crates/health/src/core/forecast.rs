//! Which days of a place to ask for, and what Open-Meteo answers.
use crate::core::weather::Spot;
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, TimeDelta, Utc};
use serde::Serialize;
use serde_json::Value;

/// The most days that one request shows or asks for.
pub(crate) const LONGEST: i64 = 42;

/// Days of one place in a row, for one request.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct Ask {
    pub spot: Spot,
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// Days that are long over come from another address.
    pub archive: bool,
}

/// A day whose readings are missing or old.
pub(crate) struct Gap {
    pub date: NaiveDate,
    pub spot: Spot,
    /// There is nothing to show for it yet.
    pub absent: bool,
}

/// What to ask for, and whether any of it has nothing to show yet.
pub(crate) fn asks(gaps: Vec<Gap>, now: DateTime<Utc>) -> (Vec<Ask>, bool) {
    let mut asks = Vec::<Ask>::new();
    let mut missing = false;
    for Gap { date, spot, absent } in gaps {
        // The sun needs 24 seconds for a tenth of a degree.
        let local = (now + TimeDelta::seconds(i64::from(spot.lon) * 24)).date_naive();
        let first = NaiveDate::from_ymd_opt(1940, 1, 1).unwrap();
        if date < first || date > local + TimeDelta::days(14) {
            continue;
        }
        missing |= absent;
        let archive = date < local - TimeDelta::days(90);
        let same = |ask: &&mut Ask| ask.spot == spot && ask.archive == archive;
        if let Some(ask) = asks.iter_mut().find(same) {
            ask.end = date;
        } else {
            asks.push(Ask {
                spot,
                start: date,
                end: date,
                archive,
            });
        }
    }
    (asks, missing)
}

/// An answer, in the form that the SQL functions store.
#[derive(Serialize)]
pub(crate) struct Forecast {
    start: NaiveDate,
    end: NaiveDate,
    lat: i32,
    lon: i32,
    at: NaiveDateTime,
    offset: i64,
    pub days: Vec<Reading>,
}

/// One day, in degrees Celsius and millimetres.
#[derive(Clone, Serialize)]
pub struct Reading {
    day: NaiveDate,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub mm: Option<f64>,
    pub code: Option<i32>,
}

/// Nothing if the answer has no day that was asked for, or one that is no date.
pub(crate) fn read(answer: &Value, ask: &Ask, now: NaiveDateTime) -> Option<Forecast> {
    let daily = &answer["daily"];
    let mut days = Vec::new();
    let times = daily["time"].as_array()?;
    for (i, value) in times.iter().take(LONGEST as usize).enumerate() {
        let raw = value.as_str()?;
        let day = raw.parse::<NaiveDate>().ok()?;
        if day.year() < 100 || raw != day.to_string() {
            return None;
        }
        if day < ask.start || day > ask.end {
            continue;
        }
        let number = |key: &str| daily[key][i].as_f64();
        days.push(Reading {
            day,
            high: number("temperature_2m_max"),
            low: number("temperature_2m_min"),
            mm: number("precipitation_sum"),
            code: number("weather_code").map(|code| code.round() as i32),
        });
    }
    (!days.is_empty()).then(|| Forecast {
        start: ask.start,
        end: ask.end,
        lat: ask.spot.lat,
        lon: ask.spot.lon,
        at: now,
        offset: answer["utc_offset_seconds"].as_i64().unwrap_or(0),
        days,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn only_requested_days_and_nullable_readings() {
        let now = day("2026-12-28").and_hms_opt(7, 0, 0).unwrap();
        let ask = Ask {
            spot: Spot { lat: -55, lon: 30 },
            start: day("2026-12-28"),
            end: day("2026-12-28"),
            archive: false,
        };
        let body = json!({"utc_offset_seconds": -28800, "daily": {
            "time":["2026-12-27","2026-12-28","2026-12-29"],
            "weather_code":[55,3,60],"temperature_2m_max":[-4,0,2]
        }});
        assert_eq!(
            json!(read(&body, &ask, now).unwrap()),
            json!({
                "start":"2026-12-28","end":"2026-12-28","lat":-55,"lon":30,
                "at":"2026-12-28T07:00:00","offset":-28800,
                "days":[{"day":"2026-12-28","code":3,"high":0.0,"low":null,"mm":null}]
            })
        );
        assert!(read(&json!({}), &ask, now).is_none());
        let other = json!({"daily":{"time":["2026-12-27"]}});
        assert!(read(&other, &ask, now).is_none());
        let odd = json!({"daily":{"time":["2026-12-28","today"]}});
        assert!(read(&odd, &ask, now).is_none());
    }

    #[test]
    fn days_in_a_row_are_one_request_for_each_place_and_address() {
        // It is already the 29th in the east, and not yet in the west.
        let now = day("2026-12-28").and_hms_opt(20, 0, 0).unwrap().and_utc();
        let (east, west) = (Spot { lat: 1, lon: 1700 }, Spot { lat: 1, lon: -1700 });
        let gap = |date: &str, spot, absent| Gap {
            date: day(date),
            spot,
            absent,
        };
        let ask = |start: &str, end: &str, spot, archive| Ask {
            spot,
            start: day(start),
            end: day(end),
            archive,
        };
        let (found, missing) = asks(
            vec![
                gap("1939-12-31", east, true),
                gap("2026-09-29", east, false),
                gap("2026-09-30", east, false),
                gap("2026-10-02", east, false),
                gap("2026-09-29", west, false),
                gap("2027-01-12", east, false),
                gap("2027-01-12", west, true),
                gap("2027-01-13", east, true),
            ],
            now,
        );
        assert_eq!(
            found,
            [
                ask("2026-09-29", "2026-09-29", east, true),
                ask("2026-09-30", "2027-01-12", east, false),
                ask("2026-09-29", "2026-09-29", west, false),
            ]
        );
        assert!(!missing, "a day that nobody can ask for is not missing");
        let (found, missing) = asks(vec![gap("2026-12-28", west, true)], now);
        assert_eq!(found, [ask("2026-12-28", "2026-12-28", west, false)]);
        assert!(missing);
    }
}
