//! The saved place and unit of an account, as the settings and the weather show them.
use chrono::NaiveDate;
use serde::Serialize;
use sqlx::FromRow;

#[derive(Default, FromRow)]
pub(super) struct Weather {
    pub(super) name: Option<String>,
    pub(super) effective_from: Option<NaiveDate>,
    pub(super) temperature_unit: Option<String>,
    pub(super) fitness_distance_unit: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WeatherResponse {
    pub(super) location: Option<Location>,
    pub(super) temperature_unit: &'static str,
}

#[derive(Serialize)]
pub(super) struct Location {
    name: String,
    since: NaiveDate,
}

impl Weather {
    pub(super) fn response(self) -> WeatherResponse {
        let unit = temperature_unit(
            self.temperature_unit.as_deref(),
            self.fitness_distance_unit.as_deref(),
        );
        let location = self
            .name
            .zip(self.effective_from)
            .map(|(name, since)| Location { name, since });
        WeatherResponse {
            location,
            temperature_unit: unit,
        }
    }
}

/// The unit for temperatures: the saved one, or what goes with the unit for distances.
pub fn temperature_unit(saved: Option<&str>, distance: Option<&str>) -> &'static str {
    match saved {
        Some("c") => "c",
        Some("f") => "f",
        _ if distance == Some("mi") => "f",
        _ => "c",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn weather_uses_saved_unit_then_distance_then_celsius() {
        assert_eq!(
            json!(Weather::default().response()),
            json!({"location": null, "temperatureUnit": "c"})
        );
        let miles = Weather {
            temperature_unit: Some("unknown".into()),
            fitness_distance_unit: Some("mi".into()),
            ..Default::default()
        };
        assert_eq!(json!(miles.response())["temperatureUnit"], "f");
        let explicit = Weather {
            name: Some("London".into()),
            effective_from: NaiveDate::from_ymd_opt(2026, 3, 9),
            temperature_unit: Some("c".into()),
            fitness_distance_unit: Some("mi".into()),
        };
        assert_eq!(
            json!(explicit.response()),
            json!({
                "location": {"name": "London", "since": "2026-03-09"}, "temperatureUnit": "c"
            })
        );
    }
}
