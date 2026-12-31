//! Fitness and notification preferences. The caller normalizes the patch.
//! Hevy account changes, including combined app requests, are handed off.
use axum::{Json, http::StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, write_auth::VerifiedWrite};

const EMAIL: &[&str] = &[
    "follows",
    "likes",
    "comments",
    "syncFailures",
    "checkInReady",
];
const BELL_ONLY: &[&str] = &["followRequests", "reconnectNeeded", "importFinished"];
const PERIODS: &[&str] = &["daily", "weekly", "monthly"];

pub(crate) fn notification_field(key: &str, value: &Value, mobile: bool) -> bool {
    match key {
        "summary" if !mobile => {
            matches!(value.as_str(), Some("off" | "daily" | "weekly" | "monthly"))
        }
        "summaries" => value.as_object().is_some_and(|flags| {
            flags
                .iter()
                .all(|(k, v)| PERIODS.contains(&k.as_str()) && v.is_boolean())
        }),
        "inApp" => value.as_object().is_some_and(|flags| {
            flags.iter().all(|(k, v)| {
                (EMAIL.contains(&k.as_str()) || BELL_ONLY.contains(&k.as_str())) && v.is_boolean()
            })
        }),
        _ => EMAIL.contains(&key) && value.is_boolean(),
    }
}

pub(crate) fn fitness_field(key: &str, value: &Value, mobile: bool) -> bool {
    match key {
        "fitnessRestSeconds" => matches!(value.as_i64(), Some(15..=900)),
        "fitnessWeightUnit" if !mobile => matches!(value.as_str(), Some("kg" | "lbs")),
        "fitnessDistanceUnit" if !mobile => matches!(value.as_str(), Some("km" | "mi")),
        "fitnessElevationUnit" if !mobile => matches!(value.as_str(), Some("m" | "ft")),
        _ => false,
    }
}

pub(crate) struct Command {
    pub(crate) data: Value,
    pub(crate) key: Option<Uuid>,
    pub(crate) hash: Option<String>,
}

type Failure = (StatusCode, Json<Value>);

fn failure(state: Option<&str>) -> Failure {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "preference write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code})))
}

type Reply = Result<Json<Value>, Failure>;

fn response(
    result: Result<Value, sqlx::Error>,
    mobile: bool,
    valid_web: fn(&Value) -> bool,
) -> Reply {
    let value =
        result.map_err(|e| failure(e.as_database_error().and_then(|db| db.code()).as_deref()))?;
    let valid = if mobile {
        value.as_object().is_some_and(|o| o.len() == 3)
            && value["status"] == 200
            && value.get("result") == Some(&Value::Null)
            && value["replayed"].is_boolean()
    } else {
        valid_web(&value)
    };
    if !valid {
        return Err(failure(None));
    }
    Ok(Json(value))
}

fn fitness_result(value: &Value) -> bool {
    // Unset choices stay null until the caller adds its saved flags and defaults.
    let keys = [
        "fitnessWeightUnit",
        "fitnessDistanceUnit",
        "fitnessElevationUnit",
        "fitnessRestSeconds",
    ];
    value.as_object().is_some_and(|o| o.len() == keys.len())
        && keys.iter().all(|k| {
            value
                .get(*k)
                .is_some_and(|v| v.is_null() || fitness_field(k, v, false))
        })
}

fn notification_result(value: &Value) -> bool {
    // Accept only fully normalized switches from the database.
    value.as_object().is_some_and(|o| {
        o.len() == EMAIL.len() + 3 && o.iter().all(|(k, v)| notification_field(k, v, false))
    }) && value["inApp"]
        .as_object()
        .is_some_and(|o| o.len() == EMAIL.len() + BELL_ONLY.len())
        && value["summaries"]
            .as_object()
            .is_some_and(|o| o.len() == PERIODS.len())
}

pub(crate) async fn save_fitness<const MOBILE: bool>(
    pool: &PgPool,
    verified: VerifiedWrite,
    cmd: Command,
) -> Reply {
    let Command { data, key, hash } = cmd;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_fitness_preferences($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(data["fitnessWeightUnit"].as_str())
    .bind(data["fitnessDistanceUnit"].as_str())
    .bind(data["fitnessElevationUnit"].as_str())
    .bind(data["fitnessRestSeconds"].as_i64().map(|n| n as i32))
    .bind(key)
    .bind(hash)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await;
    response(result, MOBILE, fitness_result)
}

pub(crate) async fn save_notifications<const MOBILE: bool>(
    pool: &PgPool,
    verified: VerifiedWrite,
    cmd: Command,
) -> Reply {
    let Command { data, key, hash } = cmd;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_notification_preferences($1, $2, $3, $4, $5)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(data)
    .bind(key)
    .bind(hash)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await;
    response(result, MOBILE, notification_result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    fn parse(data: Value, mobile: bool, allowed: fn(&str, &Value, bool) -> bool) -> Option<Value> {
        let fields = data.as_object()?;
        fields
            .iter()
            .all(|(k, v)| allowed(k, v, mobile))
            .then_some(data)
    }

    #[test]
    fn fitness_preserves_omissions_and_keeps_hevy_local() {
        for mobile in [false, true] {
            for data in [
                json!({}),
                json!({"fitnessRestSeconds":15}),
                json!({"fitnessRestSeconds":900}),
            ] {
                assert_eq!(parse(data.clone(), mobile, fitness_field), Some(data));
            }
            for invalid in [
                json!({"fitnessRestSeconds":14}),
                json!({"fitnessRestSeconds":901}),
                json!({"fitnessRestSeconds":15.5}),
                json!({"fitnessRestSeconds":null}),
                json!({"fitnessRestSeconds":"15"}),
                json!({"fitnessWeightUnit":"lb"}),
                json!({"fitnessElevationUnit":null}),
                json!({"fitnessDistanceUnit":"m"}),
                json!({"defaultRestSeconds":60}),
                json!({"sendWorkoutsToHevy":false}),
                json!({"sendWorkoutsToHevy":true,"fitnessRestSeconds":60}),
            ] {
                assert!(parse(invalid, mobile, fitness_field).is_none());
            }
        }
        for units in [
            json!({"fitnessWeightUnit":"kg","fitnessDistanceUnit":"km","fitnessElevationUnit":"m"}),
            json!({"fitnessWeightUnit":"lbs","fitnessDistanceUnit":"mi","fitnessElevationUnit":"ft"}),
        ] {
            assert_eq!(parse(units.clone(), false, fitness_field).unwrap(), units);
            assert!(parse(units, true, fitness_field).is_none());
        }
    }

    #[test]
    fn switches_are_scoped_and_only_web_accepts_the_legacy_select() {
        for mobile in [false, true] {
            for data in [
                json!({}),
                json!({"inApp":{},"summaries":{}}),
                json!({"follows":false,"inApp":{"follows":true,"followRequests":false},
                       "summaries":{"daily":true,"monthly":false}}),
            ] {
                assert_eq!(
                    parse(data.clone(), mobile, notification_field).unwrap(),
                    data
                );
            }
            for invalid in [
                json!({"likes":null}),
                json!({"comments":1}),
                json!({"followRequests":true}),
                json!({"inApp":{"moderation":false}}),
                json!({"inApp":{"likes":"true"}}),
                json!({"inApp":[]}),
                json!({"summaries":null}),
                json!({"summaries":{"off":false}}),
                json!({"summaries":{"weekly":0}}),
                json!({"summary":"yearly"}),
                json!({"summaryTrouble":{}}),
                json!({"summarySentThrough":{}}),
                json!({"email":{"friends":true}}),
                json!({"fitnessRestSeconds":60}),
            ] {
                assert!(parse(invalid, mobile, notification_field).is_none());
            }
        }
        for cadence in ["off", "daily", "weekly", "monthly"] {
            let data = json!({"summary":cadence,"summaries":{"weekly":false}});
            assert_eq!(
                parse(data.clone(), false, notification_field).unwrap(),
                data
            );
            assert!(parse(data, true, notification_field).is_none());
        }
    }

    #[test]
    fn only_public_web_fields_or_a_mobile_receipt_are_returned() {
        let units = json!({"fitnessWeightUnit":null,"fitnessDistanceUnit":"km",
                           "fitnessElevationUnit":"ft","fitnessRestSeconds":null});
        let switches = json!({
            "follows":true,"likes":false,"comments":true,"syncFailures":true,"checkInReady":true,
            "inApp":{"follows":true,"likes":true,"comments":false,"syncFailures":true,
                     "checkInReady":true,"followRequests":true,"reconnectNeeded":false,"importFinished":true},
            "summary":"off","summaries":{"daily":true,"weekly":false,"monthly":true}
        });
        for (mut web, validate) in [
            (units, fitness_result as fn(&Value) -> bool),
            (switches, notification_result),
        ] {
            assert_eq!(response(Ok(web.clone()), false, validate).unwrap().0, web);
            web["summaryTrouble"] = json!({"address":"private"});
            assert!(response(Ok(web), false, validate).is_err());
            for replayed in [false, true] {
                let receipt = json!({"status":200,"replayed":replayed,"result":null});
                let reply = response(Ok(receipt.clone()), true, validate).unwrap();
                assert_eq!(reply.0, receipt);
                assert_eq!(reply.into_response().status(), StatusCode::OK);
            }
            assert!(
                response(
                    Ok(json!({"status":200,"replayed":false,"result":{}})),
                    true,
                    validate
                )
                .is_err()
            );
        }
        for (state, status, code) in [
            ("K0001", 409, "replay"),
            ("K0002", 409, "idempotency_key_reused"),
            ("22023", 400, "bad_request"),
            ("23505", 500, "internal_error"),
        ] {
            let (actual, Json(body)) = failure(Some(state));
            assert_eq!(actual.as_u16(), status);
            assert_eq!(body, json!({"code":code}));
        }
    }
}
