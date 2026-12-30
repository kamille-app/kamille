//! The browser gateway validates the public forms. Only isolated profile
//! edits, local goal changes and complete manual targets cross this boundary.
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::{Map, Value};

// Distinguish explicit null, omission and duplicate fields, including
// optional profile settings whose omission means "keep the old value".
#[derive(Serialize)]
pub(crate) struct Fields(Map<String, Value>);
impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> de::Visitor<'de> for Object {
            type Value = Fields;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a nutrition command object")
            }
            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
                let mut fields = Map::new();
                while let Some((name, value)) = map.next_entry::<String, Value>()? {
                    if fields.insert(name, value).is_some() {
                        return Err(de::Error::custom("duplicate nutrition field"));
                    }
                }
                Ok(Fields(fields))
            }
        }
        d.deserialize_map(Object)
    }
}

pub(crate) fn day(raw: &str) -> Option<NaiveDate> {
    let date = raw.parse::<NaiveDate>().ok()?;
    (date.to_string() == raw && (1900..=2100).contains(&date.year())).then_some(date)
}

fn integer(value: &Value, min: i64, max: i64) -> bool {
    value.as_i64().is_some_and(|n| (min..=max).contains(&n))
}

fn setting(name: &str, value: &Value) -> bool {
    match name {
        "initialExpenditureKcal" => value.is_null() || integer(value, 1000, 8000),
        "checkinDayOfWeek" => integer(value, 0, 6),
        "minValidDayKcal" => integer(value, 0, 5000),
        "timelineStartHour" | "timelineEndHour" => integer(value, 0, 23),
        _ => false,
    }
}

fn valid_hours(data: &Value) -> bool {
    data["timelineStartHour"].as_i64().unwrap_or(0)
        <= data["timelineEndHour"].as_i64().unwrap_or(23)
}

fn valid_program(data: &Value) -> bool {
    if !(matches!(
        data["proteinLevel"].as_str(),
        Some("low" | "moderate" | "high" | "extra_high")
    ) && matches!(
        data["macroSplit"].as_str(),
        Some("balanced" | "low_carb" | "low_fat" | "keto")
    ) && integer(&data["caloriesKcal"], 800, 8000)
        && integer(&data["proteinCentiG"], 0, 50000)
        && integer(&data["carbsCentiG"], 0, 100000)
        && integer(&data["fatCentiG"], 0, 50000)
        && integer(&data["fiberCentiG"], 0, 20000))
    {
        return false;
    }
    let calories = data["caloriesKcal"].as_i64().unwrap();
    let energy = 4
        * (data["proteinCentiG"].as_i64().unwrap() + data["carbsCentiG"].as_i64().unwrap())
        + 9 * data["fatCentiG"].as_i64().unwrap();
    // Up to 8.5 hundredths of a kcal difference after rounding three fields.
    (energy - 100 * calories).abs() <= 20 * calories + 5008
}

/// One part of the plan. The app sends the same ones to a single address.
pub(crate) fn part(
    kind: &str,
    today: &str,
    Fields(fields): Fields,
) -> Option<(&'static str, NaiveDate, Value)> {
    let today = day(today)?;
    let len = fields.len();
    let data = Value::Object(fields);
    let kind = match kind {
        "goals"
            if len == 3
                && matches!(
                    data["goalType"].as_str(),
                    Some("gain" | "lose" | "maintain")
                )
                && integer(&data["rateMilliPct"], 0, 2000)
                && data
                    .get("weightCentiKg")
                    .is_some_and(|v| v.is_null() || integer(v, 2000, 40000)) =>
        {
            "goals"
        }
        "profile"
            if matches!(data["sex"].as_str(), Some("male" | "female"))
                && integer(&data["birthYear"], 1900, 2100)
                && integer(&data["heightTenths"], 500, 2500)
                && matches!(
                    data["activityLevel"].as_str(),
                    Some("sedentary" | "light" | "moderate" | "active" | "very_active")
                )
                && data.as_object()?.iter().all(|(k, v)| {
                    matches!(
                        k.as_str(),
                        "sex" | "birthYear" | "heightTenths" | "activityLevel"
                    ) || setting(k, v)
                })
                && valid_hours(&data) =>
        {
            "profile"
        }
        "program" if len == 7 && valid_program(&data) => "program",
        _ => return None,
    };
    Some((kind, today, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const PROFILE: &str = "profile";
    const GOALS: &str = "goals";
    const PROGRAM: &str = "program";

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Envelope {
        today: String,
        data: Fields,
    }

    fn command(kind: &str, body: &[u8]) -> Option<(&'static str, NaiveDate, Value)> {
        let Envelope { today, data } = serde_json::from_slice(body).ok()?;
        part(kind, &today, data)
    }

    fn parse(path: &str, data: Value) -> Option<(&'static str, NaiveDate, Value)> {
        command(
            path,
            json!({"today":"2024-02-29","data":data})
                .to_string()
                .as_bytes(),
        )
    }
    #[test]
    fn profile_distinguishes_clear_from_omission() {
        let data =
            json!({"sex":"female","birthYear":2000,"heightTenths":1715,"activityLevel":"active"});
        let (_, _, omitted) = parse(PROFILE, data.clone()).unwrap();
        assert_eq!(omitted, data);
        let mut clear = data.clone();
        clear["initialExpenditureKcal"] = Value::Null;
        let (_, _, cleared) = parse(PROFILE, clear.clone()).unwrap();
        assert_eq!(cleared, clear);
        for (name, value) in [
            ("timelineStartHour", Value::Null),
            ("currentWeightKg", json!(80)),
            ("birthYear", json!(1888)),
            ("userId", json!("wrong")),
        ] {
            let mut bad = data.clone();
            bad[name] = value;
            assert!(parse(PROFILE, bad).is_none());
        }
    }

    #[test]
    fn goals_require_a_single_normalized_change() {
        let goal = json!({"goalType":"gain","rateMilliPct":125,"weightCentiKg":null});
        assert!(parse(GOALS, goal.clone()).is_some());
        assert!(parse(PROGRAM, goal).is_none());
        for raw in [
            r#"{"today":"2025-02-29","data":{"goalType":"gain","rateMilliPct":125,"weightCentiKg":null}}"#,
            r#"{"today":"2024-02-29","data":{"goalType":"gain","rateMilliPct":125,"rateMilliPct":0,"weightCentiKg":null}}"#,
            r#"{"today":"2024-02-29","data":{"goalType":"gain","rateMilliPct":125,"weightCentiKg":null},"key":null}"#,
            r#"{"today":"2024-02-29","data":{"goalType":"gain","rateMilliPct":125,"extra":null}}"#,
        ] {
            assert!(command(GOALS, raw.as_bytes()).is_none());
        }
    }

    #[test]
    fn only_complete_manual_targets_are_accepted() {
        let mut data = json!({"macroSplit":"low_fat","proteinLevel":"moderate","caloriesKcal":2000,"proteinCentiG":12000,"carbsCentiG":24500,"fatCentiG":6000,"fiberCentiG":2800});
        assert!(parse(PROGRAM, data.clone()).is_some());
        data["mode"] = json!("coached");
        assert!(parse(PROGRAM, data.clone()).is_none());
        data.as_object_mut().unwrap().remove("mode");
        data["caloriesKcal"] = json!(8000);
        assert!(parse(PROGRAM, data).is_none());
    }
}
