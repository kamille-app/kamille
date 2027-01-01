//! Single-entry soft delete and restore. SQL claims the operation and returns
//! the web snapshot or a mobile receipt. The caller reloads mobile entries and photos.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::{BUSY, PREPARE, state},
    parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Web {
    data: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mobile {
    data: Value,
    key: String,
    hash: String,
}

struct Command {
    action: &'static str,
    id: Uuid,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Use the path verbatim, without percent-decoding the UUID.
    let (target, mobile) = match uri.path().strip_prefix("/api/v1/nutrition/entries/") {
        Some(target) => (target, true),
        None => (uri.path().strip_prefix("/api/nutrition/entries/")?, false),
    };
    let (action, id) = match *method {
        Method::DELETE => ("delete", parse_uuid(target)?),
        Method::POST => ("restore", parse_uuid(target.strip_suffix("/restore")?)?),
        _ => return None,
    };
    // Struct decoding rejects duplicate keys but also accepts positional arrays.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (data, key, hash) = if mobile {
        let Mobile { data, key, hash } = serde_json::from_slice(body).ok()?;
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        (data, Some(parse_uuid(&key)?), Some(hash))
    } else {
        let Web { data } = serde_json::from_slice(body).ok()?;
        (data, None, None)
    };
    data.as_object()?.is_empty().then_some(Command {
        action,
        id,
        key,
        hash,
    })
}

pub(crate) fn valid_entry(value: &Value, id: Uuid) -> bool {
    let Some(fields) = value.as_object() else {
        return false;
    };
    // The snapshot must contain every field, including explicit nulls.
    // Never forward an expanded row or an unrecognized field.
    fields.len() == 17
        && fields.iter().all(|(name, v)| match name.as_str() {
            "id" => v.as_str().is_some_and(|raw| id.to_string() == raw),
            "localDate" => v.as_str().is_some_and(|raw| {
                raw.len() == 10
                    && raw
                        .parse::<NaiveDate>()
                        .is_ok_and(|day| day.to_string() == raw)
            }),
            "loggedHour" => matches!(v.as_u64(), Some(0..=23)),
            "loggedMinute" => matches!(v.as_u64(), Some(0..=59)),
            "entryKind" => matches!(v.as_str(), Some("food" | "quick_add")),
            "foodId" => {
                v.is_null()
                    || v.as_str().is_some_and(|raw| {
                        parse_uuid(raw).is_some_and(|uuid| uuid.to_string() == raw)
                    })
            }
            "foodName" => v.is_string(),
            "brand" | "servingLabel" => v.is_null() || v.is_string(),
            "servingQuantity" | "caloriesKcal" | "proteinG" | "carbsG" | "fatG" | "fiberG" => {
                v.is_number()
            }
            "gramWeight" | "volumeMl" => v.is_null() || v.is_number(),
            _ => false,
        })
}

type Failure = (StatusCode, Json<Value>);
type Reply = Result<Json<Value>, Failure>;

fn failure(state: Option<&str>) -> Failure {
    let (status, code) = match state {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private nutrition entry mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code})))
}

fn response(result: Result<Value, sqlx::Error>, cmd: &Command) -> Reply {
    let value = result.map_err(|e| failure(state(&e).as_deref()))?;
    let valid = match (cmd.key.is_some(), cmd.action) {
        (false, "delete") => value == json!({"success":true}),
        (false, "restore") => valid_entry(&value, cmd.id),
        (true, action) => value["replayed"]
            .as_bool()
            .is_some_and(|replayed| match action {
                "delete" => value == json!({"status":204,"result":null,"replayed":replayed}),
                "restore" => {
                    value == json!({"status":200,"result":{"id":cmd.id},"replayed":replayed})
                }
                _ => false,
            }),
        _ => false,
    };
    if !valid {
        return Err(failure(None));
    }
    Ok(Json(value))
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Reply {
    let cmd = command(&method, &uri, &body).ok_or_else(|| failure(Some("22023")))?;
    // A malformed stored snapshot must not turn a rejected response into
    // a committed restore. Validate the private receipt before committing.
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| failure(state(&e).as_deref()))?;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_entry($1, $2, $3, $4, $5, $6)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.id)
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = response(result, &cmd)?;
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

    const ID: &str = "7B99E94A-E9FD-4412-A882-9719E66841CE";
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";

    fn routes() -> axum::Router<PgPool> {
        use axum::{
            Router,
            extract::DefaultBodyLimit,
            routing::{delete, post},
        };

        Router::new()
            .route("/api/nutrition/entries/{id}", delete(write))
            .route("/api/nutrition/entries/{id}/restore", post(write))
            .route("/api/v1/nutrition/entries/{id}", delete(write))
            .route("/api/v1/nutrition/entries/{id}/restore", post(write))
            .layer(DefaultBodyLimit::max(8192))
    }

    fn envelope(mobile: bool) -> Value {
        if mobile {
            json!({"data":{},"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":{}})
        }
    }

    fn path(mobile: bool, restore: bool) -> String {
        let prefix = if mobile { "/api/v1" } else { "/api" };
        let suffix = if restore { "/restore" } else { "" };
        format!("{prefix}/nutrition/entries/{ID}{suffix}?ignored=1")
    }

    fn parse(mobile: bool, restore: bool, body: &str) -> Option<Command> {
        let method = if restore {
            Method::POST
        } else {
            Method::DELETE
        };
        command(
            &method,
            &path(mobile, restore).parse().unwrap(),
            body.as_bytes(),
        )
    }

    #[test]
    fn binds_each_action_to_the_raw_uuid_and_client() {
        for mobile in [false, true] {
            let body = envelope(mobile).to_string();
            for restore in [false, true] {
                let cmd = parse(mobile, restore, &body).unwrap();
                assert_eq!(cmd.id, parse_uuid(ID).unwrap());
                assert_eq!(cmd.action, if restore { "restore" } else { "delete" });
                assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
                assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
                assert!(parse(!mobile, restore, &body).is_none());
                let method = if restore {
                    Method::POST
                } else {
                    Method::DELETE
                };
                let uri = path(mobile, restore);
                for bad in [
                    path(mobile, !restore),
                    uri.replace(ID, &ID.replace('-', "")),
                    uri.replace(ID, "invalid"),
                    uri.replace(ID, &ID.replacen('7', "%37", 1)),
                    uri.replace(ID, &format!("{ID}/extra")),
                ] {
                    assert!(command(&method, &bad.parse().unwrap(), body.as_bytes()).is_none());
                }
            }
        }
    }

    #[test]
    fn requires_an_empty_object_and_exact_envelope() {
        for mobile in [false, true] {
            let body = envelope(mobile);
            for data in [
                json!(null),
                json!([]),
                json!({"id":ID}),
                json!({"expectedVersion":1}),
                json!({"userId":"other"}),
            ] {
                let mut bad = body.clone();
                bad["data"] = data;
                assert!(parse(mobile, false, &bad.to_string()).is_none());
            }
            for bad in [
                body.to_string().replacen('{', r#"{"data":{},"#, 1),
                body.to_string()
                    .replacen('{', r#"{"operationId":"other","#, 1),
                body.to_string().replacen('{', r#"{"key":null,"#, 1),
                body.to_string().replacen('{', r#"{"hash":null,"#, 1),
                "{}".into(),
                "[{}]".into(),
                json!([{}, KEY, "a9".repeat(32)]).to_string(),
            ] {
                assert!(parse(mobile, true, &bad).is_none(), "{bad}");
            }
        }
        for field in ["key", "hash", "data"] {
            let mut body = envelope(true);
            body.as_object_mut().unwrap().remove(field);
            assert!(parse(true, false, &body.to_string()).is_none());
            body[field] = Value::Null;
            assert!(parse(true, false, &body.to_string()).is_none());
        }
        for (field, invalid) in [
            ("key", KEY.replace('-', "")),
            ("key", "invalid".into()),
            ("hash", "a".repeat(63)),
            ("hash", "a".repeat(65)),
            ("hash", "A".repeat(64)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = envelope(true);
            body[field] = json!(invalid);
            assert!(parse(true, true, &body.to_string()).is_none());
        }
    }

    fn entry() -> Value {
        json!({
            "id": ID.to_ascii_lowercase(), "localDate":"2024-02-29", "loggedHour":23,
            "loggedMinute":59, "entryKind":"food", "foodId":KEY, "foodName":"Tea",
            "brand":"Example", "servingLabel":"cup", "servingQuantity":1.25,
            "gramWeight":125.5, "caloriesKcal":2, "proteinG":0.3, "carbsG":0,
            "fatG":0, "fiberG":0, "volumeMl":125.5
        })
    }

    #[test]
    fn web_restore_requires_the_exact_bare_snapshot_for_this_id() {
        let cmd = parse(false, true, &envelope(false).to_string()).unwrap();
        let mut quick = entry();
        quick["entryKind"] = json!("quick_add");
        quick["servingQuantity"] = json!(0);
        for field in ["foodId", "brand", "servingLabel", "gramWeight", "volumeMl"] {
            quick[field] = Value::Null;
        }
        for valid in [entry(), quick] {
            assert_eq!(response(Ok(valid.clone()), &cmd).unwrap().0, valid);
            for key in valid.as_object().unwrap().keys() {
                let mut missing = valid.clone();
                missing.as_object_mut().unwrap().remove(key);
                assert!(response(Ok(missing), &cmd).is_err(), "{key}");
            }
        }
        for (key, bad) in [
            ("id", json!(ID)),
            ("id", json!(KEY)),
            ("foodId", json!(ID)),
            ("foodId", json!("bad")),
            ("localDate", json!("2023-02-29")),
            ("localDate", json!("2024-2-29")),
            ("loggedHour", json!(24)),
            ("loggedMinute", json!(1.2)),
            ("entryKind", json!("other")),
            ("foodName", Value::Null),
            ("brand", json!(true)),
            ("servingLabel", json!([])),
            ("gramWeight", json!("NaN")),
            ("volumeMl", json!("2")),
            ("proteinG", Value::Null),
            ("fiberG", json!("0")),
        ] {
            let mut value = entry();
            value[key] = bad;
            assert_eq!(
                response(Ok(value), &cmd).unwrap_err().0,
                StatusCode::INTERNAL_SERVER_ERROR,
                "{key}"
            );
        }
        for extra in [
            "userId",
            "foodKey",
            "sortOrder",
            "extraNutrients",
            "photos",
            "updatedAt",
        ] {
            let mut value = entry();
            value[extra] = Value::Null;
            assert!(response(Ok(value.clone()), &cmd).is_err());
            value.as_object_mut().unwrap().remove("brand");
            assert!(response(Ok(value), &cmd).is_err());
        }
        assert!(response(Ok(json!({"entry":entry()})), &cmd).is_err());
    }

    #[test]
    fn web_delete_and_mobile_receipts_are_action_specific_and_never_wrapped() {
        let web = parse(false, false, &envelope(false).to_string()).unwrap();
        let delete = parse(true, false, &envelope(true).to_string()).unwrap();
        let restore = parse(true, true, &envelope(true).to_string()).unwrap();
        let success = json!({"success":true});
        assert_eq!(response(Ok(success.clone()), &web).unwrap().0, success);
        assert!(response(Ok(success), &delete).is_err());
        assert!(response(Ok(json!({"success":true,"id":ID})), &web).is_err());
        for replayed in [false, true] {
            let removed = json!({"status":204,"result":null,"replayed":replayed});
            let restored =
                json!({"status":200,"result":{"id":ID.to_ascii_lowercase()},"replayed":replayed});
            for (cmd, other, value) in [(&delete, &restore, removed), (&restore, &delete, restored)]
            {
                assert_eq!(response(Ok(value.clone()), cmd).unwrap().0, value);
                assert!(response(Ok(value.clone()), other).is_err());
                assert!(response(Ok(value.clone()), &web).is_err());
                let mut extra = value;
                extra["photos"] = json!([]);
                assert!(response(Ok(extra), cmd).is_err());
            }
        }
        for invalid in [
            json!({"status":204,"replayed":true}),
            json!({"status":204,"result":null,"replayed":1}),
            json!({"status":200,"result":null,"replayed":false}),
            json!({"status":200,"result":{"id":KEY},"replayed":true}),
            json!({"status":200,"result":{"id":ID},"replayed":false}),
            json!({"status":200,"result":{"id":ID.to_ascii_lowercase(),"photos":[]},"replayed":false}),
            entry(),
        ] {
            assert!(response(Ok(invalid.clone()), &delete).is_err());
            assert!(response(Ok(invalid), &restore).is_err());
        }
    }

    #[test]
    fn maps_only_known_sql_errors_without_a_handoff() {
        for mobile in [false, true] {
            for restore in [false, true] {
                let cmd = parse(mobile, restore, &envelope(mobile).to_string()).unwrap();
                let reply = response(Ok(json!({"code":"unexecuted"})), &cmd).into_response();
                assert_eq!(reply.status(), StatusCode::INTERNAL_SERVER_ERROR);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
        for (state, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0002"), 409, "idempotency_key_reused"),
            (Some("K0004"), 404, "not_found"),
            (Some("22023"), 400, "bad_request"),
            (Some("K0007"), 500, "internal_error"),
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
    async fn only_valid_commands_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid(ID).unwrap(),
            }))
            .layer(middleware::from_fn(crate::tests::matched_route));
        for mobile in [false, true] {
            for restore in [false, true] {
                let uri = path(mobile, restore);
                let route = uri.split('?').next().unwrap().replace(ID, "{id}");
                let method = if restore { "POST" } else { "DELETE" };
                let body = envelope(mobile).to_string();
                for (verb, data, status) in [
                    (method, body.clone(), 500),
                    (method, envelope(!mobile).to_string(), 400),
                    (method, format!("{body}{}", " ".repeat(8192)), 413),
                    ("PATCH", body, 405),
                ] {
                    let request = Request::builder()
                        .method(verb)
                        .uri(&uri)
                        .body(Body::from(data))
                        .unwrap();
                    let reply = app.clone().oneshot(request).await.unwrap();
                    assert_eq!(reply.status().as_u16(), status);
                    assert_eq!(reply.headers()["x-kamille-route"], route);
                    assert!(!reply.headers().contains_key("x-kamille-write"));
                }
            }
        }
    }
}
