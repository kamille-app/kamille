//! The caller rounds the daily target. The database claims the operation,
//! updates preferences and records or replays the mobile receipt atomically.
use axum::{Extension, Json, body::Bytes, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::{BUSY, PREPARE, state},
    parse_uuid,
    write_auth::VerifiedWrite,
};

// An externally tagged variant requires exactly one field, including when
// the input repeats goalMl. A struct would also accept a positional array.
#[derive(Deserialize)]
enum Goal {
    #[serde(rename = "goalMl")]
    Ml(i32),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Web {
    data: Goal,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mobile {
    data: Goal,
    key: String,
    hash: String,
}

struct Command {
    goal_ml: i32,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(body: &[u8], mobile: bool) -> Option<Command> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (Goal::Ml(goal_ml), key, hash) = if mobile {
        let Mobile { data, key, hash } = serde_json::from_slice(body).ok()?;
        // This digest covers the original public request, before rounding.
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        (data, Some(parse_uuid(&key)?), Some(hash))
    } else {
        let Web { data } = serde_json::from_slice(body).ok()?;
        (data, None, None)
    };
    (500..=8000)
        .contains(&goal_ml)
        .then_some(Command { goal_ml, key, hash })
}

type Failure = (StatusCode, Json<Value>);
type Reply = Result<Json<Value>, Failure>;

fn failure(state: Option<&str>, mobile: bool) -> Failure {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "fluid goal write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code})))
}

fn response(result: Result<Value, sqlx::Error>, mobile: bool, goal_ml: i32) -> Reply {
    let value = result.map_err(|e| failure(state(&e).as_deref(), mobile))?;
    // The app reads the current goal after either a fresh commit or a replay.
    let valid = if mobile {
        value["replayed"].as_bool().is_some_and(|replayed| {
            value == json!({"status":200,"result":null,"replayed":replayed})
        })
    } else {
        value == json!({"goalMl":goal_ml})
    };
    if !valid {
        return Err(failure(None, mobile));
    }
    Ok(Json(value))
}

pub(crate) async fn write<const MOBILE: bool>(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Reply {
    let Command { goal_ml, key, hash } =
        command(&body, MOBILE).ok_or_else(|| failure(Some("22023"), MOBILE))?;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_fluid_goal($1, $2, $3, $4, $5)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(goal_ml)
    .bind(key)
    .bind(hash)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    response(result, MOBILE, goal_ml)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request, middleware};
    use tower::ServiceExt;

    const KEY: &str = "F2303C03-B110-4D37-A8B2-78E8C683FE44";

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, routing::put};

        Router::new()
            .route("/api/nutrition/fluid-goal", put(write::<false>))
            .route("/api/v1/nutrition/fluid-goal", put(write::<true>))
    }

    fn envelope(goal: Value, mobile: bool) -> Value {
        let data = json!({"goalMl":goal});
        if mobile {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    #[test]
    fn accepts_only_already_rounded_goals_in_range() {
        for mobile in [false, true] {
            let parse = |goal| command(envelope(goal, mobile).to_string().as_bytes(), mobile);
            for n in [500, 2501, 8000] {
                let cmd = parse(json!(n)).unwrap();
                assert_eq!(cmd.goal_ml, n);
                assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
                assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
            }
            for n in [
                json!(499),
                json!(8001),
                json!(2500.5),
                json!(2500.0),
                json!("2500"),
                json!(null),
                json!(true),
            ] {
                assert!(parse(n).is_none());
            }
        }
    }

    #[test]
    fn rejects_extra_duplicate_and_positional_fields() {
        for body in [
            r#"[{"goalMl":500}]"#,
            r#"{"data":[500]}"#,
            r#"{"data":{}}"#,
            r#"{"data":{"goalMl":500},"key":null,"hash":null}"#,
            r#"{"data":{"goalMl":500},"userId":"other"}"#,
            r#"{"data":{"goalMl":500,"date":"2026-12-27"}}"#,
            r#"{"data":{"goalMl":500,"goalMl":501}}"#,
            r#"{"data":{"goalMl":500},"data":{"goalMl":501}}"#,
        ] {
            assert!(command(body.as_bytes(), false).is_none(), "{body}");
        }
        let mobile = envelope(json!(500), true).to_string();
        for bad in [
            mobile.replace("500", "500,\"goalMl\":501"),
            mobile.replace("\"key\":", &format!(r#""key":"{KEY}","key":"#)),
            mobile.replace(
                "\"hash\":",
                &format!(r#""hash":"{}","hash":"#, "a9".repeat(32)),
            ),
            mobile.replacen('{', r#"{"operationId":"other","#, 1),
        ] {
            assert!(command(bad.as_bytes(), true).is_none());
        }
    }

    #[test]
    fn mobile_requires_both_a_uuid_and_lowercase_hex_digest() {
        for field in ["key", "hash"] {
            let mut body = envelope(json!(500), true);
            body.as_object_mut().unwrap().remove(field);
            assert!(command(body.to_string().as_bytes(), true).is_none());
            body[field] = Value::Null;
            assert!(command(body.to_string().as_bytes(), true).is_none());
        }
        for (field, value) in [
            ("key", KEY.replace('-', "")),
            ("key", "invalid".into()),
            ("hash", "a".repeat(63)),
            ("hash", "a".repeat(65)),
            ("hash", "A".repeat(64)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = envelope(json!(500), true);
            body[field] = json!(value);
            assert!(command(body.to_string().as_bytes(), true).is_none());
        }
    }

    #[test]
    fn only_returns_the_confirmed_web_goal_or_an_exact_mobile_receipt() {
        let goal = json!({"goalMl":2501});
        assert_eq!(response(Ok(goal.clone()), false, 2501).unwrap().0, goal);
        assert!(response(Ok(goal.clone()), false, 2500).is_err());
        assert!(response(Ok(goal), true, 2501).is_err());
        assert!(response(Ok(json!({"goalMl":2501,"preferences":{}})), false, 2501).is_err());
        for replayed in [false, true] {
            let receipt = json!({"status":200,"result":null,"replayed":replayed});
            assert_eq!(
                response(Ok(receipt.clone()), true, 2501).unwrap().0,
                receipt
            );
            assert!(response(Ok(receipt), false, 2501).is_err());
        }
        for invalid in [
            json!({"status":201,"result":null,"replayed":false}),
            json!({"status":200,"replayed":true}),
            json!({"status":200,"result":2501,"replayed":false}),
            json!({"status":200,"result":null,"replayed":1}),
            json!({"status":200,"result":null,"replayed":true,"goalMl":2501}),
        ] {
            assert_eq!(
                response(Ok(invalid), true, 2501).unwrap_err().0,
                StatusCode::INTERNAL_SERVER_ERROR
            );
        }
    }

    #[test]
    fn only_mobile_key_reuse_is_an_idempotency_conflict() {
        for (state, mobile, status, code) in [
            ("K0001", false, 409, "replay"),
            ("K0001", true, 409, "replay"),
            ("K0002", true, 409, "idempotency_key_reused"),
            ("K0002", false, 500, "internal_error"),
            ("22023", false, 400, "bad_request"),
            ("23505", true, 500, "internal_error"),
        ] {
            let (actual, Json(body)) = failure(Some(state), mobile);
            assert_eq!(actual.as_u16(), status);
            assert_eq!(body, json!({"code":code}));
        }
    }

    #[tokio::test]
    async fn only_matching_puts_reach_the_pool_and_fail_closed() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: Uuid::parse_str("7b99e94a-e9fd-4412-a882-9719e66841ce").unwrap(),
            }))
            .layer(middleware::from_fn(crate::tests::matched_route));
        for (path, mobile) in [
            ("/api/nutrition/fluid-goal", false),
            ("/api/v1/nutrition/fluid-goal", true),
        ] {
            for (method, keyed, status) in [
                ("PUT", mobile, 500), // closed pool
                ("PUT", !mobile, 400),
                ("POST", mobile, 405),
            ] {
                let request = Request::builder()
                    .method(method)
                    .uri(format!("{path}?userId=other"))
                    .body(Body::from(envelope(json!(2501), keyed).to_string()))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status().as_u16(), status);
                assert_eq!(reply.headers()["x-kamille-route"], path);
                assert!(!reply.headers().contains_key("x-kamille-write"));
                if method == "PUT" {
                    assert_eq!(reply.headers()["content-type"], "application/json");
                }
            }
        }
    }
}
