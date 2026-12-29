//! Bun verifies the public session and validates each operation. The private
//! assertion covers the exact method, path and bytes. One database statement
//! claims the assertion and, for mobile, records or replays the app result.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{Method, StatusCode, Uri},
    routing::{delete, post},
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/settings/weather", delete(clear_weather))
        .route("/api/v1/settings/weather/place", delete(clear_weather))
        .route("/api/nutrition/water", post(log_water))
        .route("/api/v1/nutrition/water", post(log_water))
        .route("/api/nutrition/water/{id}", delete(water))
        .route("/api/v1/nutrition/water/{id}", delete(water))
        .route("/api/v1/nutrition/water/{id}/restore", post(water))
}

type Failure = (StatusCode, Json<Value>);
type Reply = Result<Json<Value>, Failure>;

fn invalid() -> Failure {
    (StatusCode::BAD_REQUEST, Json(json!({"code":"bad_request"})))
}

fn failure(code: Option<&str>) -> Failure {
    let (status, message) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        Some("K0005") => (StatusCode::CONFLICT, "request_conflict"),
        Some("K0004" | "K0006") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => return invalid(),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code": message})))
}

fn response(result: Result<Value, sqlx::Error>) -> Reply {
    // No unexecuted marker, even if the connection was lost during dispatch.
    result.map(Json).map_err(|err| {
        let code = err.as_database_error().and_then(|e| e.code());
        failure(code.as_deref())
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Web<T = Value> {
    data: T,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mobile<T> {
    key: String,
    hash: String,
    data: T,
}

#[derive(Default)]
struct Command {
    key: Option<Uuid>,
    hash: Option<String>,
}

pub(crate) fn mobile_key(key: &str, hash: &str) -> Option<Uuid> {
    if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    parse_uuid(key)
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Serde can also decode a struct from a positional array.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    if !uri.path().starts_with("/api/v1/") {
        let web: Web = serde_json::from_slice(body).ok()?;
        return web.data.as_object()?.is_empty().then(Command::default);
    }
    let Mobile { key, hash, data }: Mobile<Value> = serde_json::from_slice(body).ok()?;
    if !data.as_object()?.is_empty() {
        return None;
    }
    Some(Command {
        key: Some(mobile_key(&key, &hash)?),
        hash: Some(hash),
    })
}

async fn clear_weather(
    State(pool): State<PgPool>,
    Extension(write): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Reply {
    let cmd = command(&uri, &body).ok_or_else(invalid)?;
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_clear_weather($1, $2, $3, $4)")
            .bind(write.user_id)
            .bind(write.operation_id)
            .bind(cmd.key)
            .bind(cmd.hash)
            .persistent(*PREPARE)
            .fetch_one(&pool)
            .await;
    response(result)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WaterData {
    local_date: String,
    logged_hour: i32,
    logged_minute: i32,
    volume_tenths_ml: i32,
    // Require an object and check every remaining field against the two wire formats.
    #[serde(flatten)]
    identity: WaterIdentity,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum WaterIdentity {
    Mobile {
        id: String,
    },
    Web {
        #[serde(rename = "clientRequestId")]
        client_request_id: Option<String>,
    },
}

struct WaterCommand {
    id: Option<Uuid>,
    local_date: NaiveDate,
    logged_hour: i32,
    logged_minute: i32,
    volume_tenths_ml: i32,
    client_request_id: Option<String>,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn water_command(uri: &Uri, body: &[u8]) -> Option<WaterCommand> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (data, key, hash) = if uri.path().starts_with("/api/v1/") {
        let Mobile { key, hash, data }: Mobile<WaterData> = serde_json::from_slice(body).ok()?;
        (data, Some(mobile_key(&key, &hash)?), Some(hash))
    } else {
        let Web { data }: Web<WaterData> = serde_json::from_slice(body).ok()?;
        (data, None, None)
    };
    let dates = if key.is_some() {
        "1900-01-01"..="2100-12-31"
    } else {
        "0100-01-01"..="9999-12-31"
    };
    let local_date = data.local_date.parse::<NaiveDate>().ok()?;
    if local_date.to_string() != data.local_date
        || !dates.contains(&data.local_date.as_str())
        || !(0..=23).contains(&data.logged_hour)
        || !(0..=59).contains(&data.logged_minute)
        || !(1..=50_000).contains(&data.volume_tenths_ml)
    {
        return None;
    }
    let (id, client_request_id) = match (key, data.identity) {
        (Some(_), WaterIdentity::Mobile { id }) => {
            let id = parse_uuid(&id)?;
            if id.get_version() != Some(Version::Random) {
                return None;
            }
            (Some(id), None)
        }
        (None, WaterIdentity::Web { client_request_id }) => {
            if let Some(raw) = &client_request_id
                && (js_trim(raw) != raw
                    || raw.contains('\0')
                    || !(1..=200).contains(&raw.encode_utf16().count()))
            {
                return None;
            }
            (None, client_request_id)
        }
        _ => return None,
    };
    Some(WaterCommand {
        id,
        local_date,
        logged_hour: data.logged_hour,
        logged_minute: data.logged_minute,
        volume_tenths_ml: data.volume_tenths_ml,
        client_request_id,
        key,
        hash,
    })
}

pub(crate) async fn log_water(
    State(pool): State<PgPool>,
    Extension(write): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Reply {
    let cmd = water_command(&uri, &body).ok_or_else(invalid)?;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_log_water($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(write.user_id)
    .bind(write.operation_id)
    .bind(cmd.id)
    .bind(cmd.local_date)
    .bind(cmd.logged_hour)
    .bind(cmd.logged_minute)
    .bind(cmd.volume_tenths_ml)
    .bind(cmd.client_request_id)
    .bind(cmd.key)
    .bind(cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    response(result)
}

pub(crate) async fn water(
    State(pool): State<PgPool>,
    Extension(write): Extension<VerifiedWrite>,
    Path(raw): Path<String>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Reply {
    let cmd = command(&uri, &body).ok_or_else(invalid)?;
    let id = parse_uuid(&raw).ok_or_else(invalid)?;
    let deleted = match method {
        Method::DELETE => true,
        Method::POST if cmd.key.is_some() => false,
        _ => return Err(invalid()),
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_set_water_deleted($1, $2, $3, $4, $5, $6)",
    )
    .bind(write.user_id)
    .bind(write.operation_id)
    .bind(id)
    .bind(deleted)
    .bind(cmd.key)
    .bind(cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    response(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-4412-A882-9719E66841CE";
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";

    fn mobile(data: Value) -> Value {
        json!({"key":KEY, "hash":"a9".repeat(32), "data":data})
    }

    #[test]
    fn weather_only_accepts_mobile_fields_on_v1() {
        let web = "/api/settings/weather".parse().unwrap();
        let app = "/api/v1/settings/weather/place".parse().unwrap();
        let empty = command(&web, br#"{"data":{}}"#).unwrap();
        assert!(empty.key.is_none() && empty.hash.is_none());
        let body = mobile(json!({})).to_string();
        let cmd = command(&app, body.as_bytes()).unwrap();
        assert_eq!(cmd.key, parse_uuid(KEY));
        assert_eq!(cmd.hash, Some("a9".repeat(32)));
        assert!(command(&web, body.as_bytes()).is_none());
        assert!(command(&app, br#"{"data":{}}"#).is_none());
        for body in [
            r#"{"data":{},"key":null,"hash":null}"#,
            r#"{"data":{},"data":{}}"#,
            r#"{"data":[]}"#,
            r#"{"data":null}"#,
            r#"[{}]"#,
        ] {
            assert!(command(&web, body.as_bytes()).is_none());
        }
        for data in [
            json!({"id":KEY}),
            json!({"id":"bad"}),
            json!({"id":ID,"title":"unauthorized"}),
        ] {
            assert!(command(&app, mobile(data).to_string().as_bytes()).is_none());
        }
    }

    #[test]
    fn mobile_requires_a_uuid_and_a_lowercase_sha256_digest() {
        let uri = "/api/v1/settings/weather/place".parse().unwrap();
        for (field, invalid) in [
            ("key", json!("bad")),
            ("key", Value::Null),
            ("hash", Value::Null),
            ("hash", json!("a".repeat(63))),
            ("hash", json!("a".repeat(65))),
            ("hash", json!("A".repeat(64))),
            ("hash", json!("g".repeat(64))),
        ] {
            let mut body = mobile(json!({}));
            body[field] = invalid;
            assert!(command(&uri, body.to_string().as_bytes()).is_none());
        }
    }

    fn glass() -> Value {
        json!({"localDate":"2024-02-29","loggedHour":23,"loggedMinute":59,"volumeTenthsMl":2501})
    }

    fn app_glass() -> Value {
        let mut data = glass();
        data["id"] = json!(ID);
        mobile(data)
    }

    #[test]
    fn water_preserves_normalized_tenths_and_separates_web_and_app_ids() {
        let web = "/api/nutrition/water".parse().unwrap();
        let app = "/api/v1/nutrition/water".parse().unwrap();
        let mut body = json!({"data":glass()});
        let cmd = water_command(&web, body.to_string().as_bytes()).unwrap();
        assert_eq!(
            cmd.local_date,
            NaiveDate::from_ymd_opt(2024, 2, 29).unwrap()
        );
        assert_eq!(
            (cmd.logged_hour, cmd.logged_minute, cmd.volume_tenths_ml),
            (23, 59, 2501)
        );
        assert!(cmd.id.is_none() && cmd.key.is_none() && cmd.hash.is_none());
        assert!(cmd.client_request_id.is_none());
        for (date, volume, request_id) in [
            ("0100-01-01", 1, None),
            ("9999-12-31", 50_000, Some("💧".repeat(100))),
        ] {
            body["data"] = json!({"localDate":date,"loggedHour":0,"loggedMinute":0,
                "volumeTenthsMl":volume,"clientRequestId":request_id});
            let cmd = water_command(&web, body.to_string().as_bytes()).unwrap();
            assert_eq!(cmd.client_request_id, request_id);
        }
        for date in ["1900-01-01", "2100-12-31"] {
            let mut body = app_glass();
            body["data"]["localDate"] = json!(date);
            let cmd = water_command(&app, body.to_string().as_bytes()).unwrap();
            assert_eq!(cmd.id, parse_uuid(ID));
            assert_eq!(cmd.key, parse_uuid(KEY));
            assert_eq!(cmd.hash, Some("a9".repeat(32)));
            assert!(cmd.client_request_id.is_none());
        }
    }

    #[test]
    fn water_rejects_invalid_fields_and_mixed_envelopes() {
        let web = "/api/nutrition/water".parse().unwrap();
        let app = "/api/v1/nutrition/water".parse().unwrap();
        let rejects = |uri: &Uri, body: Value| {
            assert!(
                water_command(uri, body.to_string().as_bytes()).is_none(),
                "{body}"
            );
        };
        for (field, value) in [
            ("localDate", json!("0099-01-01")),
            ("localDate", json!("2023-02-29")),
            ("localDate", json!("2024-2-29")),
            ("loggedHour", json!(-1)),
            ("loggedHour", json!(24)),
            ("loggedMinute", json!(-1)),
            ("loggedMinute", json!(60)),
            ("volumeTenthsMl", json!(0)),
            ("volumeTenthsMl", json!(50_001)),
            ("volumeTenthsMl", json!(1.5)),
            ("volumeTenthsMl", json!("2501")),
            ("volumeMl", json!(250)),
            ("userId", json!("other")),
        ] {
            let mut body = json!({"data":glass()});
            body["data"][field] = value.clone();
            rejects(&web, body);
            let mut body = app_glass();
            body["data"][field] = value;
            rejects(&app, body);
        }
        for id in ["", " space", "end\u{feff}", "a\0b", &"💧".repeat(101)] {
            let mut data = glass();
            data["clientRequestId"] = json!(id);
            rejects(&web, json!({"data":data}));
        }
        for (field, value) in [
            ("id", json!(KEY)),
            ("id", Value::Null),
            ("localDate", json!("1899-12-31")),
            ("localDate", json!("2101-01-01")),
            ("clientRequestId", json!("web")),
            ("clientRequestId", Value::Null),
        ] {
            let mut body = app_glass();
            body["data"][field] = value;
            rejects(&app, body);
        }
        for (field, value) in [("key", json!("bad")), ("hash", json!("A".repeat(64)))] {
            let mut body = app_glass();
            body[field] = value;
            rejects(&app, body);
        }
        rejects(&app, mobile(glass()));
        rejects(&web, json!({"data":app_glass()["data"]}));
        rejects(&web, mobile(glass()));
        rejects(&web, json!([glass()]));
        rejects(&web, json!({"data":["2024-02-29",23,59,2501]}));
        rejects(
            &web,
            json!({"data":{"localDate":"2024-02-29","loggedHour":0,"volumeTenthsMl":1}}),
        );
        let duplicate = br#"{"data":{
            "localDate":"2024-02-29","loggedHour":0,"loggedMinute":0,"volumeTenthsMl":1,
            "clientRequestId":"a","clientRequestId":"b"
        }}"#;
        assert!(water_command(&web, duplicate).is_none());
    }

    #[tokio::test]
    async fn only_valid_commands_reach_the_writer_on_each_route() {
        // A closed pool returns 500 on dispatch. No connection can be opened.
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: Uuid::parse_str(ID).unwrap(),
        }));
        let web = json!({"data":{}});
        let app_body = mobile(json!({}));
        for (method, path, valid) in [
            ("DELETE", "/api/settings/weather".into(), web.clone()),
            (
                "DELETE",
                "/api/v1/settings/weather/place".into(),
                app_body.clone(),
            ),
            (
                "POST",
                "/api/nutrition/water".into(),
                json!({"data":glass()}),
            ),
            ("POST", "/api/v1/nutrition/water".into(), app_glass()),
            ("DELETE", format!("/api/nutrition/water/{ID}"), web.clone()),
            (
                "DELETE",
                format!("/api/v1/nutrition/water/{ID}"),
                app_body.clone(),
            ),
            (
                "POST",
                format!("/api/v1/nutrition/water/{ID}/restore"),
                app_body.clone(),
            ),
        ] {
            let mut extra = valid.clone();
            extra["userId"] = json!("other");
            let other = if path.starts_with("/api/v1/") {
                &web
            } else {
                &app_body
            };
            for (body, status) in [
                (&valid, StatusCode::INTERNAL_SERVER_ERROR),
                (&extra, StatusCode::BAD_REQUEST),
                (other, StatusCode::BAD_REQUEST),
            ] {
                let request = Request::builder()
                    .method(method)
                    .uri(path.as_str())
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
        for (method, path, status) in [
            (
                "DELETE",
                "/api/nutrition/water/not-a-uuid",
                StatusCode::BAD_REQUEST,
            ),
            (
                "POST",
                "/api/nutrition/water/not-a-uuid",
                StatusCode::METHOD_NOT_ALLOWED,
            ),
            (
                "POST",
                "/api/nutrition/water/not-a-uuid/restore",
                StatusCode::NOT_FOUND,
            ),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .body(Body::from(web.to_string()))
                .unwrap();
            assert_eq!(app.clone().oneshot(request).await.unwrap().status(), status);
        }
    }

    #[test]
    fn forwards_confirmed_results_and_only_public_failure_codes() {
        use axum::response::IntoResponse;

        for result in [
            json!({"status":204,"result":null,"replayed":true}),
            json!({"status":201,"result":{"id":ID},"replayed":false}),
            json!({"water":{"id":ID,"localDate":"2024-02-29","loggedHour":23,
                "loggedMinute":59,"volumeMl":250.1},"replayed":true}),
        ] {
            let reply = response(Ok(result.clone())).unwrap();
            assert_eq!(reply.0, result);
            assert_eq!(reply.into_response().status(), StatusCode::OK);
        }
        for (state, status, code) in [
            ("K0001", 409, "replay"),
            ("K0002", 409, "idempotency_key_reused"),
            ("K0003", 409, "id_taken"),
            ("K0004", 404, "not_found"),
            ("K0005", 409, "request_conflict"),
            ("K0006", 404, "not_found"),
            ("22023", 400, "bad_request"),
            ("23505", 500, "internal_error"),
        ] {
            let (actual, Json(body)) = failure(Some(state));
            assert_eq!(actual.as_u16(), status);
            assert_eq!(body, json!({"code":code}));
        }
        let (status, Json(body)) = response(Err(sqlx::Error::PoolTimedOut)).unwrap_err();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, json!({"code":"internal_error"}));
    }
}
