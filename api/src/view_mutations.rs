//! Built-in task display settings. Bun resolves reference views locally and
//! sends both clients' options in storage units, including priority.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::put,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/view-options", put(write::<false>))
        .route("/api/v1/tasks/view-options", put(write::<true>))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Fields,
    key: Option<String>,
    hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Fields {
    view_key: String,
    grouped_by: Option<String>,
    sorted_by: Option<String>,
    sort_order: Option<String>,
    show_completed: bool,
    priority: Option<i32>,
    label: Option<String>,
}

struct Command {
    data: Fields,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(body: &[u8], mobile: bool) -> Option<Command> {
    // Serde accepts positional arrays for structs and missing Option fields.
    // Require both objects and all seven fields, then decode the original
    // bytes to catch duplicates, including a repeated null.
    let raw: Value = serde_json::from_slice(body).ok()?;
    if raw.as_object()?.values().any(Value::is_null) || raw.get("data")?.as_object()?.len() != 7 {
        return None;
    }
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    let key = match (mobile, key, &hash) {
        (false, None, None) => None,
        (true, Some(key), Some(hash))
            if hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            Some(parse_uuid(&key)?)
        }
        _ => return None,
    };

    if !matches!(data.view_key.as_str(), "today" | "upcoming" | "inbox")
        || !matches!(
            data.grouped_by.as_deref(),
            None | Some("due_date" | "added_date" | "deadline" | "priority" | "label" | "project")
        )
        || !matches!(
            data.sorted_by.as_deref(),
            None | Some(
                "alphabetically" | "due_date" | "added_date" | "deadline" | "priority" | "project"
            )
        )
        || !matches!(data.sort_order.as_deref(), None | Some("asc" | "desc"))
        || (data.sorted_by.is_none() && data.sort_order.is_some())
        || !matches!(data.priority, None | Some(1..=4))
        || data.label.as_deref().is_some_and(|s| {
            s.contains('\0') || js_trim(s) != s || !(1..=60).contains(&s.encode_utf16().count())
        })
    {
        return None;
    }
    Some(Command { data, key, hash })
}

fn failure(code: Option<&str>, mobile: bool) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private task view options mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn response(result: Result<Value, sqlx::Error>, mobile: bool, view_key: &str) -> Response {
    let value = match result {
        Ok(value) => value,
        Err(error) => {
            return failure(
                error.as_database_error().and_then(|e| e.code()).as_deref(),
                mobile,
            );
        }
    };
    let valid = if mobile {
        value.as_object().is_some_and(|o| o.len() == 3)
            && value["status"] == 200
            && value["result"] == json!({"view":view_key})
            && value["replayed"].is_boolean()
    } else {
        value.as_object().is_some_and(|o| o.len() == 1)
            && value["version"]
                .as_i64()
                .is_some_and(|n| (1..=i64::from(i32::MAX)).contains(&n))
    };
    if !valid {
        return failure(None, mobile);
    }
    Json(value).into_response()
}

pub(crate) async fn write<const MOBILE: bool>(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some(Command { data, key, hash }) = command(&body, MOBILE) else {
        return failure(Some("22023"), MOBILE);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_task_view_options($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(&data.view_key)
    .bind(data.grouped_by)
    .bind(data.sorted_by)
    .bind(data.sort_order)
    .bind(data.show_completed)
    .bind(data.priority)
    .bind(data.label)
    .bind(key)
    .bind(hash)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    response(result, MOBILE, &data.view_key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn envelope(mobile: bool) -> Value {
        let data = json!({
            "viewKey":"today","groupedBy":null,"sortedBy":null,"sortOrder":null,
            "showCompleted":false,"priority":null,"label":null
        });
        if mobile {
            json!({"data":data,"key":KEY,"hash":"9a".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(body: &Value, mobile: bool) -> Option<Command> {
        command(body.to_string().as_bytes(), mobile)
    }

    #[test]
    fn canonical_fields_are_shared_and_priority_is_already_converted() {
        for mobile in [false, true] {
            let mut body = envelope(mobile);
            let defaults = parse(&body, mobile).unwrap();
            assert_eq!(defaults.key, if mobile { parse_uuid(KEY) } else { None });
            assert_eq!(defaults.hash, mobile.then(|| "9a".repeat(32)));
            assert!(!defaults.data.show_completed);
            assert_eq!(defaults.data.priority, None);
            for (group, sort) in [
                ("label", "alphabetically"),
                ("due_date", "due_date"),
                ("added_date", "added_date"),
                ("deadline", "deadline"),
                ("priority", "priority"),
                ("project", "project"),
            ] {
                body["data"]["groupedBy"] = json!(group);
                body["data"]["sortedBy"] = json!(sort);
                assert!(parse(&body, mobile).is_some());
            }
            body["data"]["showCompleted"] = json!(true);
            body["data"]["label"] = json!("💡".repeat(30));
            for (view, order, priority) in [
                ("today", "asc", 1),
                ("upcoming", "desc", 2),
                ("inbox", "asc", 3),
                ("today", "desc", 4),
            ] {
                body["data"]["viewKey"] = json!(view);
                body["data"]["sortOrder"] = json!(order);
                body["data"]["priority"] = json!(priority);
                let data = parse(&body, mobile).unwrap().data;
                assert_eq!(data.view_key, view);
                assert_eq!(data.priority, Some(priority));
                assert_eq!(data.sort_order.as_deref(), Some(order));
                assert!(data.show_completed);
            }
        }
    }

    #[test]
    fn rejects_reference_views_noncanonical_options_and_bad_labels() {
        for (field, value) in [
            ("viewKey", json!("label:home")),
            ("viewKey", json!(format!("project:{KEY}"))),
            ("viewKey", json!(format!("filter:{KEY}"))),
            ("viewKey", json!("Today")),
            ("viewId", Value::Null),
            ("userId", json!("other")),
            ("groupedBy", json!("alphabetically")),
            ("sortedBy", json!("label")),
            ("sortOrder", json!("asc")),
            ("showCompleted", Value::Null),
            ("showCompleted", json!(0)),
            ("priority", json!(0)),
            ("priority", json!(5)),
            ("priority", json!(1.5)),
            ("priority", json!("1")),
            ("label", json!("")),
            ("label", json!("💡".repeat(30) + "x")),
            ("label", json!("\u{feff}x")),
            ("label", json!("x\u{a0}")),
            ("label", json!("x\0y")),
        ] {
            let mut body = envelope(false);
            body["data"][field] = value;
            assert!(parse(&body, false).is_none(), "{field}");
        }
        let mut body = envelope(true);
        body["data"]["sortedBy"] = json!("priority");
        body["data"]["sortOrder"] = json!("ascending");
        assert!(parse(&body, true).is_none());
    }

    #[test]
    fn requires_all_fields_once_and_only_mobile_receipts() {
        for mobile in [false, true] {
            let body = envelope(mobile);
            assert!(parse(&body, !mobile).is_none());
            for field in body["data"].as_object().unwrap().keys() {
                let mut missing = body.clone();
                missing["data"].as_object_mut().unwrap().remove(field);
                assert!(parse(&missing, mobile).is_none(), "{field}");
            }
            for field in ["key", "hash"] {
                let mut invalid = body.clone();
                invalid[field] = Value::Null;
                assert!(parse(&invalid, mobile).is_none());
                if mobile {
                    invalid.as_object_mut().unwrap().remove(field);
                    assert!(parse(&invalid, true).is_none());
                }
            }
            let raw = body.to_string();
            for invalid in [
                raw.replace(r#""label":null"#, r#""label":null,"label":null"#),
                raw.replace(r#""label":null"#, r#""label":"\ud800""#),
                raw.replace(r#""data":"#, r#""data":{},"data":"#),
                raw.replacen('{', r#"{"userId":"other","#, 1),
            ] {
                assert!(command(invalid.as_bytes(), mobile).is_none());
            }
        }
        let mut body = envelope(false);
        assert!(parse(&json!([body["data"], null, null]), false).is_none());
        body["data"] = json!(["today", null, null, null, false, null, null]);
        assert!(parse(&body, false).is_none());
        for (field, value) in [
            ("key", "invalid".to_owned()),
            ("hash", "A".repeat(64)),
            ("hash", "a".repeat(63)),
            ("hash", "z".repeat(64)),
        ] {
            let mut body = envelope(true);
            body[field] = json!(value);
            assert!(parse(&body, true).is_none());
        }
    }

    async fn assert_json(reply: Response, status: u16, body: Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        assert_eq!(
            to_bytes(reply.into_body(), 1024).await.unwrap(),
            body.to_string()
        );
    }

    #[tokio::test]
    async fn only_returns_a_positive_int4_version_or_the_exact_mobile_receipt() {
        let web = json!({"version":i32::MAX});
        let receipt = json!({"status":200,"result":{"view":"today"},"replayed":false});
        for (mobile, value) in [
            (false, web.clone()),
            (true, receipt.clone()),
            (
                true,
                json!({"status":200,"result":{"view":"today"},"replayed":true}),
            ),
        ] {
            assert_json(response(Ok(value.clone()), mobile, "today"), 200, value).await;
        }
        for (mobile, value) in [
            (false, receipt),
            (false, json!({"version":0})),
            (false, json!({"version":1.5})),
            (false, json!({"version":2147483648_i64})),
            (false, json!({"version":1,"code":"unexecuted"})),
            (true, web),
            (true, json!({"code":"unexecuted"})),
            (
                true,
                json!({"status":200,"result":{"view":"inbox"},"replayed":true}),
            ),
            (
                true,
                json!({"status":200,"result":{"view":"today","id":KEY},"replayed":true}),
            ),
            (
                true,
                json!({"status":201,"result":{"view":"today"},"replayed":true}),
            ),
            (
                true,
                json!({"status":200,"result":{"view":"today"},"replayed":0}),
            ),
        ] {
            assert_json(
                response(Ok(value), mobile, "today"),
                500,
                json!({"code":"internal_error"}),
            )
            .await;
        }
    }

    #[tokio::test]
    async fn view_writes_never_permit_fallback() {
        for reply in [
            response(Ok(json!({"code":"unexecuted"})), false, "inbox"),
            failure(Some("K0007"), true),
        ] {
            assert_eq!(reply.status(), 500);
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
        for (mobile, sql, status, code) in [
            (false, Some("K0007"), 500, "internal_error"),
            (false, Some("K0001"), 409, "replay"),
            (true, Some("K0001"), 409, "replay"),
            (true, Some("K0002"), 409, "idempotency_key_reused"),
            (true, Some("22023"), 400, "bad_request"),
            (false, Some("57014"), 500, "internal_error"),
            (true, None, 500, "internal_error"),
        ] {
            assert_json(failure(sql, mobile), status, json!({"code":code})).await;
        }
    }

    #[tokio::test]
    async fn put_only_and_closed_pool_never_signals_a_retry() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid("7B99E94A-E9FD-4412-A882-9719E66841CE").unwrap(),
        }));
        for (mobile, path) in [
            (false, "/api/tasks/view-options"),
            (true, "/api/v1/tasks/view-options"),
        ] {
            let body = envelope(mobile).to_string();
            for (method, input, status) in [
                ("PUT", body.clone(), 500),
                ("PUT", envelope(!mobile).to_string(), 400),
                ("POST", body.clone(), 405),
                ("PUT", format!("{body:8192}"), 500),
                ("PUT", format!("{body:8193}"), 413),
            ] {
                let req = Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::from(input))
                    .unwrap();
                let reply = app.clone().oneshot(req).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
