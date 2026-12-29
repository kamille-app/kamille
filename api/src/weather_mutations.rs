//! Bun resolves the viewer's day and rounds coordinates before signing.
//! Both clients reload their settings after a confirmed commit or replay.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    routing::put,
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/settings/weather", put(save_weather_place::<false>))
        .route(
            "/api/v1/settings/weather/place",
            put(save_weather_place::<true>),
        )
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Place,
    key: Option<String>,
    hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Place {
    effective_from: String,
    name: String,
    latitude_tenths: i32,
    longitude_tenths: i32,
}

struct Command {
    effective_from: NaiveDate,
    name: String,
    latitude_tenths: i32,
    longitude_tenths: i32,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(body: &[u8], mobile: bool) -> Option<Command> {
    // Serde structs also accept positional arrays and Option accepts null.
    // Check object shape and presence, then decode the bytes to catch duplicates.
    let raw: Value = serde_json::from_slice(body).ok()?;
    let fields = raw.as_object()?;
    fields.get("data")?.as_object()?;
    if fields.contains_key("key") != mobile || fields.contains_key("hash") != mobile {
        return None;
    }
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    let key = if mobile {
        let digest = hash.as_deref()?;
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        Some(parse_uuid(key.as_deref()?)?)
    } else {
        None
    };
    let effective_from = data.effective_from.parse::<NaiveDate>().ok()?;
    if effective_from.to_string() != data.effective_from
        || !("1900-01-01"..="2100-12-31").contains(&data.effective_from.as_str())
        || js_trim(&data.name) != data.name
        || data.name.contains('\0')
        || !(1..=200).contains(&data.name.encode_utf16().count())
        || !(-900..=900).contains(&data.latitude_tenths)
        || !(-1800..=1800).contains(&data.longitude_tenths)
    {
        return None;
    }
    Some(Command {
        effective_from,
        name: data.name,
        latitude_tenths: data.latitude_tenths,
        longitude_tenths: data.longitude_tenths,
        key,
        hash,
    })
}

type Failure = (StatusCode, Json<Value>);
type Reply = Result<Json<Value>, Failure>;

fn failure(state: Option<&str>) -> Failure {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private weather place save failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code})))
}

fn response(value: Value, mobile: bool) -> Reply {
    let valid = if mobile {
        value["replayed"].as_bool().is_some_and(|replayed| {
            value == json!({"status":200,"result":null,"replayed":replayed})
        })
    } else {
        value == json!({"success":true})
    };
    if !valid {
        return Err(failure(None));
    }
    Ok(Json(value))
}

async fn save_weather_place<const MOBILE: bool>(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Reply {
    let cmd = command(&body, MOBILE).ok_or_else(|| failure(Some("22023")))?;
    let mut tx = pool.begin().await.map_err(|_| failure(None))?;
    let value = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_save_weather_place($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.effective_from)
    .bind(cmd.name)
    .bind(cmd.latitude_tenths)
    .bind(cmd.longitude_tenths)
    .bind(cmd.key)
    .bind(cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| failure(e.as_database_error().and_then(|db| db.code()).as_deref()))?;
    // Roll back the claim and place together if the wrapper returns a bad receipt.
    let reply = response(value, MOBILE)?;
    tx.commit().await.map_err(|_| failure(None))?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request, middleware, response::IntoResponse};
    use tower::ServiceExt;

    const KEY: &str = "BA300900-B110-4D37-A8B2-78E8C683FE44";

    fn envelope(mobile: bool) -> Value {
        let data = json!({
            "effectiveFrom":"2000-02-29", "name":"Bergen",
            "latitudeTenths":604, "longitudeTenths":-53
        });
        if mobile {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(body: &Value, mobile: bool) -> Option<Command> {
        command(&serde_json::to_vec(body).unwrap(), mobile)
    }

    #[test]
    fn preserves_the_prepared_day_place_and_client_identity() {
        for mobile in [false, true] {
            let body = envelope(mobile);
            let cmd = parse(&body, mobile).unwrap();
            assert_eq!(cmd.effective_from.to_string(), "2000-02-29");
            assert_eq!(cmd.name, "Bergen");
            assert_eq!(cmd.latitude_tenths, 604);
            assert_eq!(cmd.longitude_tenths, -53);
            assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
            assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
            assert!(parse(&body, !mobile).is_none());
        }
    }

    #[test]
    fn requires_exact_objects_and_rejects_duplicate_fields_at_both_levels() {
        for mobile in [false, true] {
            let body = envelope(mobile);
            let raw = body.to_string();
            for path in ["", "/data"] {
                for (field, value) in body.pointer(path).unwrap().as_object().unwrap() {
                    let mut bad = body.clone();
                    bad.pointer_mut(path)
                        .unwrap()
                        .as_object_mut()
                        .unwrap()
                        .remove(field);
                    assert!(parse(&bad, mobile).is_none(), "{field}");
                    bad.pointer_mut(path).unwrap()[field] = Value::Null;
                    assert!(parse(&bad, mobile).is_none(), "{field}");
                    let key = format!(r#""{field}":"#);
                    let duplicate = raw.replacen(&key, &format!("{key}{value},{key}"), 1);
                    assert!(command(duplicate.as_bytes(), mobile).is_none(), "{field}");
                }
                for field in [
                    "userId",
                    "operationId",
                    "place",
                    "latitude",
                    "longitude",
                    "region",
                    "temperatureUnit",
                    "timeZone",
                ] {
                    let mut extra = body.clone();
                    extra.pointer_mut(path).unwrap()[field] = Value::Null;
                    assert!(parse(&extra, mobile).is_none(), "{field}");
                }
            }
            let mut positional = body.clone();
            positional["data"] = json!(["2000-02-29", "Bergen", 604, -53]);
            assert!(parse(&positional, mobile).is_none());
            let outer = json!([body["data"], body["key"], body["hash"]]);
            assert!(parse(&outer, mobile).is_none());
            assert!(command(raw.replace("Bergen", r"\ud800").as_bytes(), mobile).is_none());
        }
        for field in ["key", "hash"] {
            let mut web = envelope(false);
            web[field] = Value::Null;
            assert!(parse(&web, false).is_none());
        }
    }

    #[test]
    fn requires_a_canonical_day_and_storable_js_trimmed_name() {
        let mut body = envelope(false);
        for day in ["1900-01-01", "2100-12-31"] {
            body["data"]["effectiveFrom"] = json!(day);
            for name in [
                "🌎".repeat(100),
                "My location".into(),
                "\u{85}Bergen".into(),
            ] {
                body["data"]["name"] = json!(name);
                assert!(parse(&body, false).is_some());
            }
        }
        for day in [
            "1899-12-31",
            "2101-01-01",
            "1900-02-29",
            "2000-2-29",
            "2000-02-29Z",
        ] {
            body["data"]["effectiveFrom"] = json!(day);
            assert!(parse(&body, false).is_none(), "{day}");
        }
        body = envelope(false);
        for name in [
            "",
            " ",
            "\u{feff}Bergen",
            "Bergen\u{a0}",
            "Ber\0gen",
            &format!("{}a", "🌎".repeat(100)),
        ] {
            body["data"]["name"] = json!(name);
            assert!(parse(&body, false).is_none());
        }
    }

    #[test]
    fn only_accepts_bounded_integer_tenths() {
        for (field, max) in [("latitudeTenths", 900), ("longitudeTenths", 1800)] {
            let mut body = envelope(true);
            for n in [-max, 0, max] {
                body["data"][field] = json!(n);
                assert!(parse(&body, true).is_some(), "{field}");
            }
            for bad in [
                json!(-max - 1),
                json!(max + 1),
                json!(1.0),
                json!(0.5),
                json!("1"),
                json!(true),
                json!(i64::MAX),
            ] {
                body["data"][field] = bad;
                assert!(parse(&body, true).is_none(), "{field}");
            }
        }
    }

    #[test]
    fn mobile_requires_a_uuid_key_and_lowercase_hex_digest() {
        for (field, bad) in [
            ("key", KEY.replace('-', "")),
            ("key", "invalid".into()),
            ("key", KEY.replace("-A8B2", "-08B2")),
            ("hash", "a".repeat(63)),
            ("hash", "a".repeat(65)),
            ("hash", "A".repeat(64)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = envelope(true);
            body[field] = json!(bad);
            assert!(parse(&body, true).is_none(), "{field}");
        }
    }

    #[test]
    fn accepts_only_web_success_or_a_matching_mobile_save_receipt() {
        let web = json!({"success":true});
        assert_eq!(response(web.clone(), false).unwrap().0, web);
        assert!(response(web, true).is_err());
        for replayed in [false, true] {
            let receipt = json!({"status":200,"result":null,"replayed":replayed});
            assert_eq!(response(receipt.clone(), true).unwrap().0, receipt);
            assert!(response(receipt, false).is_err());
        }
        for bad in [
            json!({"success":false}),
            json!({"success":true,"name":"Bergen"}),
            json!({"status":204,"result":null,"replayed":true}),
            json!({"status":200,"result":{},"replayed":false}),
            json!({"status":200,"replayed":false}),
            json!({"status":200,"result":null}),
            json!({"status":200,"result":null,"replayed":1}),
            json!({"status":200,"result":null,"replayed":true,"extra":null}),
            json!({"code":"unexecuted"}),
            Value::Null,
        ] {
            for mobile in [false, true] {
                assert_eq!(
                    response(bad.clone(), mobile).unwrap_err().0,
                    StatusCode::INTERNAL_SERVER_ERROR
                );
            }
        }
    }

    #[test]
    fn maps_known_sql_states_without_a_handoff() {
        for (state, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0002"), 409, "idempotency_key_reused"),
            (Some("22023"), 400, "bad_request"),
            (Some("K0007"), 500, "internal_error"),
            (Some("23503"), 500, "internal_error"),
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
    async fn put_and_delete_share_paths_but_accept_distinct_commands() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = crate::mutations::routes()
            .merge(routes())
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid("7b99e94a-e9fd-4412-a882-9719e66841ce").unwrap(),
            }))
            .layer(middleware::from_fn(crate::observe));
        for (mobile, path) in [
            (false, "/api/settings/weather"),
            (true, "/api/v1/settings/weather/place"),
        ] {
            let save = envelope(mobile).to_string();
            let mut clear = envelope(mobile);
            clear["data"] = json!({});
            // Only valid commands reach the closed pool.
            for (verb, data, status) in [
                ("PUT", save.clone(), 500),
                ("PUT", envelope(!mobile).to_string(), 400),
                ("PUT", clear.to_string(), 400),
                ("PUT", format!("{save}{}", " ".repeat(8192)), 413),
                ("DELETE", clear.to_string(), 500),
                ("DELETE", save.clone(), 400),
                ("POST", save, 405),
            ] {
                let request = Request::builder()
                    .method(verb)
                    .uri(format!("{path}?timeZone=Europe%2FOslo"))
                    .body(Body::from(data))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status().as_u16(), status, "{verb} {path}");
                assert_eq!(reply.headers()["x-kamille-route"], path);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
