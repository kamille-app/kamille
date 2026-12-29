//! The browser gateway validates the public forms. Only isolated profile
//! edits, local goal changes and complete manual targets cross this boundary.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::put,
};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::{Map, Value, json};
use sqlx::PgPool;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/goals", put(write))
        .route("/api/nutrition/profile", put(write))
        .route("/api/nutrition/program", put(write))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    today: String,
    data: Fields,
}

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

struct Command {
    kind: &'static str,
    today: NaiveDate,
    data: Value,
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

fn command(path: &str, body: &[u8]) -> Option<Command> {
    // Struct decoding alone also accepts positional arrays.
    serde_json::from_slice::<Value>(body).ok()?.as_object()?;
    let Envelope { today, data } = serde_json::from_slice(body).ok()?;
    let (kind, today, data) = part(path.strip_prefix("/api/nutrition/")?, &today, data)?;
    Some(Command { kind, today, data })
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

fn failure(state: Option<&str>) -> Response {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "nutrition plan write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code}))).into_response()
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let obj = value.as_object()?;
    let valid = match cmd.kind {
        "goals" => {
            obj.len() == 2
                && parse_uuid(value["id"].as_str()?).is_some()
                && day(value["startedOn"].as_str()?).is_some()
        }
        "program" => {
            obj.len() == 2
                && parse_uuid(value["id"].as_str()?).is_some()
                && parse_uuid(value["goalId"].as_str()?).is_some()
        }
        "profile" => {
            obj.len() == 5
                && valid_hours(&value)
                && obj
                    .iter()
                    .all(|(k, v)| setting(k, v) && cmd.data.get(k).is_none_or(|sent| sent == v))
        }
        _ => false,
    };
    valid.then(|| Json(value).into_response())
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if headers.contains_key("x-kamille-write") {
        return failure(Some("22023"));
    }
    let Some(cmd) = command(uri.path(), &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_nutrition_plan($1, $2, $3, $4, $5)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.kind)
    .bind(cmd.today)
    .bind(&cmd.data)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const PROFILE: &str = "/api/nutrition/profile";
    const GOALS: &str = "/api/nutrition/goals";
    const PROGRAM: &str = "/api/nutrition/program";

    fn parse(path: &str, data: Value) -> Option<Command> {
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
        let omitted = parse(PROFILE, data.clone()).unwrap();
        let receipt = json!({"initialExpenditureKcal":2300,"checkinDayOfWeek":1,"minValidDayKcal":500,"timelineStartHour":6,"timelineEndHour":22});
        assert!(checked_reply(&omitted, receipt.clone()).is_some());
        let mut clear = data.clone();
        clear["initialExpenditureKcal"] = Value::Null;
        let cmd = parse(PROFILE, clear).unwrap();
        assert!(checked_reply(&cmd, receipt).is_none());
        assert!(checked_reply(&cmd, json!({"code":"unexecuted","extra":null})).is_none());
        let fallback = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
        assert_eq!(fallback.status(), StatusCode::NO_CONTENT);
        assert_eq!(fallback.headers()["x-kamille-write"], "unexecuted");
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
