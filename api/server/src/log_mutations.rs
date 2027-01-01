//! The app's macro-only quick adds, in integer hundredths. The caller reloads
//! the entry after a confirmed commit or replay.
use axum::{Extension, Json, body::Bytes, extract::State, http::StatusCode};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{
    database::{BUSY, PREPARE, state},
    js_trim, parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: QuickAdd,
    key: String,
    hash: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct QuickAdd {
    kind: String,
    id: String,
    local_date: String,
    logged_hour: i32,
    logged_minute: i32,
    name: String,
    calories_kcal100: i32,
    protein_g100: i32,
    carbs_g100: i32,
    fat_g100: i32,
    fiber_g100: i32,
}

struct Command {
    data: QuickAdd,
    id: Uuid,
    date: NaiveDate,
    key: Uuid,
    hash: String,
}

fn entry_id(raw: &str) -> Option<Uuid> {
    let id = parse_uuid(raw)?;
    (id.get_version() == Some(Version::Random) && id.to_string() == raw).then_some(id)
}

fn command(body: &[u8]) -> Option<Command> {
    // Structs also accept positional arrays and conflate absent and null.
    // Check object shape, then decode the original bytes to catch duplicates.
    let raw: Value = serde_json::from_slice(body).ok()?;
    raw.get("data")?.as_object()?;
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let id = entry_id(&data.id)?;
    let key = parse_uuid(&key)?;
    let date = data.local_date.parse::<NaiveDate>().ok()?;
    if data.kind != "quick_add"
        || date.to_string() != data.local_date
        || !("1900-01-01"..="2100-12-31").contains(&data.local_date.as_str())
        || !(0..=23).contains(&data.logged_hour)
        || !(0..=59).contains(&data.logged_minute)
        || js_trim(&data.name) != data.name
        || data.name.contains('\0')
        || !(1..=120).contains(&data.name.encode_utf16().count())
        || !(0..=1_000_000).contains(&data.calories_kcal100)
        || ![
            data.protein_g100,
            data.carbs_g100,
            data.fat_g100,
            data.fiber_g100,
        ]
        .into_iter()
        .all(|n| (0..=100_000).contains(&n))
    {
        return None;
    }
    Some(Command {
        data,
        id,
        date,
        key,
        hash,
    })
}

type Failure = (StatusCode, Json<Value>);
type Reply = Result<Json<Value>, Failure>;

fn failure(state: Option<&str>) -> Failure {
    let (status, code) = match state {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private nutrition quick add failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code})))
}

fn response(value: Value, id: Uuid) -> Reply {
    let valid = value["replayed"].as_bool().is_some_and(|replayed| {
        value == json!({"status":201,"result":{"id":id},"replayed":replayed})
    });
    if !valid {
        return Err(failure(None));
    }
    Ok(Json(value))
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Reply {
    let cmd = command(&body).ok_or_else(|| failure(Some("22023")))?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| failure(state(&e).as_deref()))?;
    let value = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_quick_add(
            $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.id)
    .bind(cmd.date)
    .bind(cmd.data.logged_hour)
    .bind(cmd.data.logged_minute)
    .bind(cmd.data.name)
    .bind(cmd.data.calories_kcal100)
    .bind(cmd.data.protein_g100)
    .bind(cmd.data.carbs_g100)
    .bind(cmd.data.fat_g100)
    .bind(cmd.data.fiber_g100)
    .bind(cmd.key)
    .bind(cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| failure(state(&e).as_deref()))?;
    // A malformed or mismatched receipt must roll back the insert and claim.
    let reply = response(value, cmd.id)?;
    tx.commit()
        .await
        .map_err(|e| failure(state(&e).as_deref()))?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request, middleware, response::IntoResponse};
    use tower::ServiceExt;

    const ID: &str = "7b99e94a-e9fd-4412-a882-9719e66841ce";
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, extract::DefaultBodyLimit, routing::post};

        Router::new()
            .route("/api/v1/nutrition/entries", post(write))
            .layer(DefaultBodyLimit::max(8192))
    }

    fn envelope() -> Value {
        let data = json!({
            "kind":"quick_add", "id":ID, "localDate":"2000-02-29", "loggedHour":23,
            "loggedMinute":59, "name":"Quick add", "caloriesKcal100":1_000_000,
            "proteinG100":100_000, "carbsG100":125, "fatG100":1, "fiberG100":0
        });
        json!({"data":data, "key":KEY, "hash":"a9".repeat(32)})
    }

    fn parse(body: &Value) -> Option<Command> {
        command(&serde_json::to_vec(body).unwrap())
    }

    #[test]
    fn binds_the_client_and_preserves_integer_hundredths() {
        let body = envelope();
        let cmd = parse(&body).unwrap();
        assert_eq!(cmd.id, parse_uuid(ID).unwrap());
        assert_eq!(cmd.key, parse_uuid(KEY).unwrap());
        assert_eq!(cmd.hash, "a9".repeat(32));
        assert_eq!(cmd.date.to_string(), "2000-02-29");
        assert_eq!(cmd.data.carbs_g100, 125);
        assert_eq!(cmd.data.fat_g100, 1);
        for date in ["1900-01-01", "2100-12-31"] {
            let mut valid = body.clone();
            valid["data"]["localDate"] = json!(date);
            valid["data"]["loggedHour"] = json!(0);
            valid["data"]["loggedMinute"] = json!(0);
            valid["data"]["name"] = json!("🍊".repeat(60));
            assert!(parse(&valid).is_some());
        }
    }

    #[test]
    fn rejects_missing_null_duplicate_extra_and_positional_fields() {
        let body = envelope();
        let raw = body.to_string();
        for path in ["", "/data"] {
            for (field, value) in body.pointer(path).unwrap().as_object().unwrap() {
                let mut bad = body.clone();
                bad.pointer_mut(path)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .remove(field);
                assert!(parse(&bad).is_none(), "{field}");
                bad.pointer_mut(path).unwrap()[field] = Value::Null;
                assert!(parse(&bad).is_none(), "{field}");
                let key = format!(r#""{field}":"#);
                let duplicate = raw.replacen(&key, &format!("{key}{value},{key}"), 1);
                assert!(command(duplicate.as_bytes()).is_none(), "{field}");
            }
        }
        for field in [
            "volumeMl",
            "foodId",
            "external",
            "servingLabel",
            "servingQuantity",
            "userId",
        ] {
            let mut bad = body.clone();
            bad["data"][field] = Value::Null;
            assert!(parse(&bad).is_none());
        }
        let mut extra = body;
        extra["userId"] = json!("other");
        assert!(parse(&extra).is_none());
        assert!(command(raw.replace("Quick add", r"\ud800").as_bytes()).is_none());
        let data = envelope()["data"].clone();
        assert!(parse(&json!([data, KEY, "a9".repeat(32)])).is_none());
        let mut mobile = envelope();
        mobile["data"] = json!(["quick_add", ID, "2000-02-29", 23, 59, "Tea", 1, 2, 3, 4, 5]);
        assert!(parse(&mobile).is_none());
    }

    #[test]
    fn requires_normalized_names_dates_times_and_macros() {
        for (field, bad) in [
            ("kind", json!("food")),
            ("localDate", json!("1900-02-29")),
            ("localDate", json!("2000-2-29")),
            ("localDate", json!("1899-12-31")),
            ("localDate", json!("2101-01-01")),
            ("name", json!("")),
            ("name", json!("\u{feff}Tea")),
            ("name", json!("Tea ")),
            ("name", json!("Tea\0")),
            ("name", json!(format!("{}a", "🍊".repeat(60)))),
        ] {
            let mut body = envelope();
            body["data"][field] = bad;
            assert!(parse(&body).is_none(), "{field}");
        }
        for (field, max) in [
            ("loggedHour", 23),
            ("loggedMinute", 59),
            ("caloriesKcal100", 1_000_000),
            ("proteinG100", 100_000),
            ("carbsG100", 100_000),
            ("fatG100", 100_000),
            ("fiberG100", 100_000),
        ] {
            let mut body = envelope();
            for n in [0, max] {
                body["data"][field] = json!(n);
                assert!(parse(&body).is_some(), "{field}");
            }
            for bad in [
                json!(-1),
                json!(max + 1),
                json!(1.0),
                json!(0.5),
                json!("1"),
                json!(true),
            ] {
                body["data"][field] = bad;
                assert!(parse(&body).is_none(), "{field}");
            }
        }
    }

    #[test]
    fn mobile_requires_canonical_v4_id_uuid_key_and_lower_hex_hash() {
        for bad in [
            ID.to_uppercase(),
            ID.replace('-', ""),
            KEY.into(),
            ID.replace("-a882", "-0882"),
        ] {
            let mut body = envelope();
            body["data"]["id"] = json!(bad);
            assert!(parse(&body).is_none());
        }
        for (field, bad) in [
            ("key", KEY.replace('-', "")),
            ("key", "invalid".into()),
            ("hash", "a".repeat(63)),
            ("hash", "a".repeat(65)),
            ("hash", "A".repeat(64)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = envelope();
            body[field] = json!(bad);
            assert!(parse(&body).is_none());
        }
    }

    #[test]
    fn accepts_only_the_matching_mobile_receipt() {
        let id = parse_uuid(ID).unwrap();
        let web = json!({"id":ID});
        assert!(response(web, id).is_err());
        for replayed in [false, true] {
            let receipt = json!({"status":201,"result":{"id":ID},"replayed":replayed});
            assert_eq!(response(receipt.clone(), id).unwrap().0, receipt);
        }
        for bad in [
            json!({"id":ID,"name":"Tea"}),
            json!({"status":200,"result":{"id":ID},"replayed":false}),
            json!({"status":201,"result":{"id":ID},"replayed":1}),
            json!({"status":201,"result":{"id":ID}}),
            json!({"status":201,"result":{"id":"8b99e94a-e9fd-4412-a882-9719e66841ce"},"replayed":true}),
            json!({"status":201,"result":{"id":ID,"photos":[]},"replayed":false}),
            json!({"status":201,"result":{"id":ID},"replayed":true,"extra":null}),
            json!({"code":"unexecuted"}),
            Value::Null,
        ] {
            assert_eq!(
                response(bad.clone(), id).unwrap_err().0,
                StatusCode::INTERNAL_SERVER_ERROR
            );
        }
    }

    #[test]
    fn maps_only_known_sql_states_without_a_handoff() {
        for (state, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0002"), 409, "idempotency_key_reused"),
            (Some("K0003"), 409, "id_taken"),
            (Some("22023"), 400, "bad_request"),
            (Some("23505"), 500, "internal_error"),
            (None, 500, "internal_error"),
        ] {
            let (actual, Json(body)) = failure(state);
            assert_eq!(actual.as_u16(), status);
            assert_eq!(body, json!({"code":code}));
            assert!(
                !(actual, Json(body))
                    .into_response()
                    .headers()
                    .contains_key("x-kamille-write")
            );
        }
    }

    #[tokio::test]
    async fn only_valid_posts_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid(ID).unwrap(),
            }))
            .layer(middleware::from_fn(crate::tests::matched_route));
        let path = "/api/v1/nutrition/entries";
        let body = envelope().to_string();
        for (verb, data, status) in [
            ("POST", body.clone(), 500),
            ("POST", json!({"data":envelope()["data"]}).to_string(), 400),
            ("POST", format!("{body}{}", " ".repeat(8192)), 413),
            ("PUT", body, 405),
        ] {
            let request = Request::builder()
                .method(verb)
                .uri(path)
                .body(Body::from(data))
                .unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();
            assert_eq!(reply.status().as_u16(), status);
            assert_eq!(reply.headers()["x-kamille-route"], path);
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
    }
}
