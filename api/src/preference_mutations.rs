//! Bun signs normalized patches. Hevy account changes, including combined
//! mobile requests, stay in Bun's transaction.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::StatusCode,
    routing::{patch, post},
};
use serde::{Deserialize, de};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/preferences", post(fitness::<false>))
        .route("/api/v1/fitness/preferences", patch(fitness::<true>))
        .route("/api/settings/notifications", patch(notifications::<false>))
        .route(
            "/api/v1/settings/notifications",
            patch(notifications::<true>),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Web {
    data: Patch,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mobile {
    data: Patch,
    key: String,
    hash: String,
}

// Keep omissions distinct from false and reject duplicate keys before
// serde_json::Value could collapse them, including in nested switch maps.
struct Patch(Map<String, Value>);

impl<'de> Deserialize<'de> for Patch {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> de::Visitor<'de> for Object {
            type Value = Patch;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a preference object")
            }

            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Patch, A::Error> {
                let mut fields = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    let value = match key.as_str() {
                        "summaries" | "inApp" => Value::Object(map.next_value::<Patch>()?.0),
                        _ => map.next_value::<Value>()?,
                    };
                    if fields.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate preference"));
                    }
                }
                Ok(Patch(fields))
            }
        }
        d.deserialize_map(Object)
    }
}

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

fn command(body: &[u8], mobile: bool, allowed: fn(&str, &Value, bool) -> bool) -> Option<Command> {
    // Serde also accepts positional arrays for the outer structs.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (Patch(data), key, hash) = if mobile {
        let Mobile { data, key, hash } = serde_json::from_slice(body).ok()?;
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        (data, Some(parse_uuid(&key)?), Some(hash))
    } else {
        let Web { data } = serde_json::from_slice(body).ok()?;
        (data, None, None)
    };
    data.iter()
        .all(|(k, v)| allowed(k, v, mobile))
        .then_some(Command {
            data: Value::Object(data),
            key,
            hash,
        })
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
    // Unset choices stay null until Bun builds its saved flags and defaults.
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
    // Only fully normalized public switches can leave the private service.
    value.as_object().is_some_and(|o| {
        o.len() == EMAIL.len() + 3 && o.iter().all(|(k, v)| notification_field(k, v, false))
    }) && value["inApp"]
        .as_object()
        .is_some_and(|o| o.len() == EMAIL.len() + BELL_ONLY.len())
        && value["summaries"]
            .as_object()
            .is_some_and(|o| o.len() == PERIODS.len())
}

async fn fitness<const MOBILE: bool>(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Reply {
    let cmd = command(&body, MOBILE, fitness_field).ok_or_else(|| failure(Some("22023")))?;
    save_fitness::<MOBILE>(&pool, verified, cmd).await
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

async fn notifications<const MOBILE: bool>(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Reply {
    let cmd = command(&body, MOBILE, notification_field).ok_or_else(|| failure(Some("22023")))?;
    save_notifications::<MOBILE>(&pool, verified, cmd).await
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
    use axum::{body::Body, http::Request, response::IntoResponse};
    use tower::ServiceExt;

    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";

    fn envelope(data: Value, mobile: bool) -> Value {
        if mobile {
            json!({"key": KEY, "hash":"a9".repeat(32), "data":data})
        } else {
            json!({"data":data})
        }
    }

    fn parse(
        data: Value,
        mobile: bool,
        allowed: fn(&str, &Value, bool) -> bool,
    ) -> Option<Command> {
        command(
            envelope(data, mobile).to_string().as_bytes(),
            mobile,
            allowed,
        )
    }

    #[test]
    fn rejects_ambiguous_objects_and_invalid_receipts() {
        for body in [
            r#"[{}]"#,
            r#"{"data":[]}"#,
            r#"{"data":null}"#,
            r#"{"data":{},"key":null,"hash":null}"#,
            r#"{"data":{},"data":{}}"#,
            r#"{"data":{"likes":true,"likes":false}}"#,
            r#"{"data":{"inApp":{"likes":true,"likes":true}}}"#,
            r#"{"data":{"summaries":{"monthly":true,"monthly":false}}}"#,
        ] {
            assert!(command(body.as_bytes(), false, notification_field).is_none());
        }
        for (field, value) in [
            ("key", json!(null)),
            ("key", json!("invalid")),
            ("hash", json!(null)),
            ("hash", json!("a".repeat(63))),
            ("hash", json!("A".repeat(64))),
            ("hash", json!("g".repeat(64))),
            ("hash", json!("a".repeat(65))),
        ] {
            let mut body = envelope(json!({}), true);
            body[field] = value;
            assert!(command(body.to_string().as_bytes(), true, fitness_field).is_none());
        }
    }

    #[test]
    fn fitness_preserves_omissions_and_keeps_hevy_local() {
        for mobile in [false, true] {
            for data in [
                json!({}),
                json!({"fitnessRestSeconds":15}),
                json!({"fitnessRestSeconds":900}),
            ] {
                let cmd = parse(data.clone(), mobile, fitness_field).unwrap();
                assert_eq!(cmd.data, data);
                assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
                assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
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
            assert_eq!(
                parse(units.clone(), false, fitness_field).unwrap().data,
                units
            );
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
                    parse(data.clone(), mobile, notification_field)
                        .unwrap()
                        .data,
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
                parse(data.clone(), false, notification_field).unwrap().data,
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

    #[tokio::test]
    async fn each_route_requires_the_matching_envelope_before_dispatch() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: Uuid::parse_str("7b99e94a-e9fd-4412-a882-9719e66841ce").unwrap(),
        }));
        for (method, path, data) in [
            (
                "POST",
                "/api/fitness/preferences",
                json!({"fitnessWeightUnit":"lbs"}),
            ),
            (
                "PATCH",
                "/api/v1/fitness/preferences",
                json!({"fitnessRestSeconds":60}),
            ),
            (
                "PATCH",
                "/api/settings/notifications",
                json!({"summary":"off"}),
            ),
            (
                "PATCH",
                "/api/v1/settings/notifications",
                json!({"inApp":{"comments":false}}),
            ),
        ] {
            let mobile = path.starts_with("/api/v1/");
            let valid = envelope(data, mobile);
            let mut extra = valid.clone();
            extra["userId"] = json!("other");
            for (body, status) in [
                (valid, StatusCode::INTERNAL_SERVER_ERROR), // closed pool
                (extra, StatusCode::BAD_REQUEST),
                (envelope(json!({}), !mobile), StatusCode::BAD_REQUEST),
            ] {
                let request = Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
