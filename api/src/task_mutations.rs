//! Plain task creation in an explicit project. Bun sends stored priorities.
//! SQL owns ordering, replay claims, Todoist checks and mobile receipts.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::{DateTime, SecondsFormat};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks", post(write::<false>))
        .route("/api/v1/tasks", post(write::<true>))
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
    project_id: String,
    content: String,
    description: Option<String>,
    priority: Option<i32>,
    client_request_id: Option<String>,
    id: Option<String>,
}

struct Command {
    task_id: Option<Uuid>,
    project_id: Uuid,
    content: String,
    description: Option<String>,
    priority: Option<i32>,
    client_request_id: Option<String>,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn normalized(value: &str, min: usize, max: usize) -> bool {
    !value.contains('\0')
        && js_trim(value) == value
        && (min..=max).contains(&value.encode_utf16().count())
}

fn command(body: &[u8], mobile: bool) -> Option<Command> {
    // Serde permits positional structs and treats null as an absent Option.
    // Check both objects, then decode the original bytes to reject duplicates.
    let raw: Value = serde_json::from_slice(body).ok()?;
    for object in [&raw, raw.get("data")?] {
        if object.as_object()?.values().any(Value::is_null) {
            return None;
        }
    }
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    let (task_id, key) = match (mobile, data.id, key, &hash) {
        (false, None, None, None) => (None, None),
        (true, Some(id), Some(key), Some(hash))
            if data.client_request_id.is_none()
                && hash.len() == 64
                && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            let id = parse_uuid(&id)?;
            if id.get_version() != Some(Version::Random) {
                return None;
            }
            (Some(id), Some(parse_uuid(&key)?))
        }
        _ => return None,
    };
    if !normalized(&data.content, 1, 500)
        || data
            .description
            .as_deref()
            .is_some_and(|s| !normalized(s, 0, 16000))
        || data
            .client_request_id
            .as_deref()
            .is_some_and(|s| !normalized(s, 1, 128))
        || !matches!(data.priority, None | Some(1..=4))
    {
        return None;
    }
    Some(Command {
        task_id,
        project_id: parse_uuid(&data.project_id)?,
        content: data.content,
        description: data.description,
        priority: data.priority,
        client_request_id: data.client_request_id,
        key,
        hash,
    })
}

fn unexecuted() -> Response {
    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
}

fn failure(code: Option<&str>, mobile: bool) -> Response {
    let (status, reason) = match code {
        Some("K0007") if mobile => return unexecuted(),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") if mobile => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private task creation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn utc_millis(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        s.len() == 24
            && DateTime::parse_from_rfc3339(s)
                .is_ok_and(|dt| dt.to_rfc3339_opts(SecondsFormat::Millis, true) == s)
    })
}

fn fresh_task(value: &Value, cmd: &Command) -> bool {
    let Some(id) = value["id"].as_str().and_then(parse_uuid) else {
        return false;
    };
    let Some(order) = value["childOrder"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
    else {
        return false;
    };
    utc_millis(&value["createdAt"])
        && utc_millis(&value["updatedAt"])
        && *value
            == json!({
                "id":id, "projectId":cmd.project_id, "sectionId":null, "parentTaskId":null,
                "content":cmd.content, "description":cmd.description.as_deref().unwrap_or(""),
                "priority":cmd.priority.unwrap_or(1), "labels":[], "due":null, "deadline":null,
                "duration":null, "childOrder":order, "dayOrder":-1, "isCollapsed":false,
                "isUncompletable":false, "checked":false, "completedAt":null,
                "createdAt":value["createdAt"], "updatedAt":value["updatedAt"],
                "version":1, "subtasks":{"total":0,"done":0}, "commentCount":0
            })
}

fn response(cmd: &Command, result: Result<Value, sqlx::Error>) -> Response {
    let value = match result {
        Ok(value) => value,
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            return failure(code.as_deref(), cmd.task_id.is_some());
        }
    };
    let valid = if let Some(id) = cmd.task_id {
        value.as_object().is_some_and(|o| o.len() == 3)
            && value["status"] == 201
            && value["result"] == json!({"taskId":id})
            && value["replayed"].is_boolean()
    } else {
        // Web SQL reclaims the operation after rolling back the task write.
        if value == json!({"code":"unexecuted"}) {
            return unexecuted();
        }
        fresh_task(&value, cmd)
    };
    if !valid {
        return failure(None, cmd.task_id.is_some());
    }
    Json(value).into_response()
}

pub(crate) async fn write<const MOBILE: bool>(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&body, MOBILE) else {
        return failure(Some("22023"), MOBILE);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_task_create($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.task_id)
    .bind(cmd.project_id)
    .bind(&cmd.content)
    .bind(cmd.description.as_deref())
    .bind(cmd.priority)
    .bind(cmd.client_request_id.as_deref())
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    response(&cmd, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-4412-A882-9719E66841CE";
    const PROJECT: &str = "A54B8078-CFD0-4B42-93E5-D9EB86813B2D";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn envelope(mobile: bool) -> Value {
        let mut data = json!({"projectId":PROJECT,"content":"Read @ home"});
        if mobile {
            data["id"] = json!(ID);
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(body: &Value, mobile: bool) -> Option<Command> {
        command(body.to_string().as_bytes(), mobile)
    }

    #[test]
    fn preserves_storage_priority_and_omissions_for_sql() {
        for mobile in [false, true] {
            let mut body = envelope(mobile);
            let cmd = parse(&body, mobile).unwrap();
            assert_eq!(cmd.project_id.to_string(), PROJECT.to_lowercase());
            assert_eq!(cmd.content, "Read @ home");
            assert_eq!(cmd.task_id, mobile.then(|| parse_uuid(ID).unwrap()));
            assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
            assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
            assert!(
                cmd.description.is_none()
                    && cmd.priority.is_none()
                    && cmd.client_request_id.is_none()
            );
            body["data"]["description"] = json!("");
            for p in 1..=4 {
                body["data"]["priority"] = json!(p);
                let cmd = parse(&body, mobile).unwrap();
                assert_eq!(cmd.priority, Some(p));
                assert_eq!(cmd.description.as_deref(), Some(""));
            }
            for invalid in [json!(0), json!(5), json!(1.5), json!("4"), json!(false)] {
                body["data"]["priority"] = invalid;
                assert!(parse(&body, mobile).is_none());
            }
        }
    }

    #[test]
    fn requires_canonical_js_text_and_counts_utf16_units() {
        for (field, limit) in [
            ("content", 500),
            ("clientRequestId", 128),
            ("description", 16000),
        ] {
            let mut body = envelope(false);
            let boundary = "💡".repeat(limit / 2);
            body["data"][field] = json!(boundary);
            let cmd = parse(&body, false).unwrap();
            if field == "clientRequestId" {
                assert_eq!(cmd.client_request_id.as_deref(), Some(boundary.as_str()));
            }
            body["data"][field] = json!(boundary + "x");
            assert!(parse(&body, false).is_none());
            for invalid in [" ", "\u{feff}a", "a\u{a0}", "x\0y", "x\n"] {
                body["data"][field] = json!(invalid);
                assert!(parse(&body, false).is_none());
            }
            body["data"][field] = json!("");
            assert_eq!(parse(&body, false).is_some(), field == "description");
        }
    }

    #[test]
    fn rejects_mixed_commands_and_ambiguous_envelopes() {
        for mobile in [false, true] {
            let body = envelope(mobile);
            for field in ["projectId", "content"] {
                let mut missing = body.clone();
                missing["data"].as_object_mut().unwrap().remove(field);
                assert!(parse(&missing, mobile).is_none());
            }
            for (field, value) in [
                ("userId", json!("other")),
                ("labels", json!([])),
                ("due", json!({})),
                ("deadline", json!({})),
                ("duration", json!(1)),
                ("sectionId", json!(ID)),
                ("parentTaskId", json!(ID)),
                ("childOrder", json!(0)),
                ("dayOrder", json!(-1)),
                ("isCollapsed", json!(false)),
                ("isUncompletable", json!(false)),
                ("quickAdd", json!("tomorrow")),
                ("today", json!("2026-01-01")),
                ("description", Value::Null),
                ("priority", Value::Null),
                ("clientRequestId", Value::Null),
                ("projectId", json!(PROJECT.replace('-', ""))),
            ] {
                let mut mixed = body.clone();
                mixed["data"][field] = value;
                assert!(parse(&mixed, mobile).is_none(), "{field}");
            }
            let mut unexpected = body.clone();
            unexpected["operationId"] = json!(ID);
            assert!(parse(&unexpected, mobile).is_none());
            assert!(parse(&body, !mobile).is_none());
        }
        for raw in [
            r#"{"data":{"projectId":"P","content":"x","content":"y"}}"#,
            r#"{"data":null,"data":{"projectId":"P","content":"x"}}"#,
            r#"{"data":{"projectId":"P","content":"\ud800"}}"#,
            r#"{"data":{"projectId":"P","content":"x"},"hash":null}"#,
            r#"{"data":["P","x","",1,"req",null]}"#,
            r#"[{"projectId":"P","content":"x"},null,null]"#,
        ] {
            assert!(command(raw.replace('P', PROJECT).as_bytes(), false).is_none());
        }
    }

    #[test]
    fn only_mobile_requires_a_v4_task_id_and_paired_receipt() {
        let mut web = envelope(false);
        web["data"]["id"] = json!(ID);
        assert!(parse(&web, false).is_none());
        let mut app = envelope(true);
        app["data"]["clientRequestId"] = json!("quick-add");
        assert!(parse(&app, true).is_none());
        for field in ["id", "key", "hash"] {
            let mut app = envelope(true);
            let object = if field == "id" {
                &mut app["data"]
            } else {
                &mut app
            };
            object.as_object_mut().unwrap().remove(field);
            assert!(parse(&app, true).is_none());
        }
        for (field, invalid) in [
            ("id", KEY.to_owned()),
            ("id", ID.replace("-A882", "-0882")),
            ("key", KEY.replace('-', "")),
            ("key", format!("{KEY} ")),
            ("hash", "A".repeat(64)),
            ("hash", "z".repeat(64)),
            ("hash", "9".repeat(63)),
        ] {
            let mut app = envelope(true);
            if field == "id" {
                app["data"][field] = json!(invalid);
            } else {
                app[field] = json!(invalid);
            }
            assert!(parse(&app, true).is_none());
        }
    }

    async fn expect_json(reply: Response, status: u16, value: Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        assert_eq!(
            to_bytes(reply.into_body(), 8192).await.unwrap(),
            value.to_string()
        );
    }

    #[tokio::test]
    async fn only_the_matching_sql_handoff_allows_bun_to_run() {
        let web = parse(&envelope(false), false).unwrap();
        let app = parse(&envelope(true), true).unwrap();
        let marker = json!({"code":"unexecuted"});
        for reply in [
            response(&web, Ok(marker.clone())),
            failure(Some("K0007"), true),
        ] {
            assert_eq!(reply.status(), 204);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
        }
        for reply in [
            failure(Some("K0007"), false),
            response(&app, Ok(marker)),
            response(&web, Ok(json!({"code":"unexecuted","extra":true}))),
            failure(Some("K0002"), false),
            failure(Some("K0003"), false),
            response(&web, Err(sqlx::Error::PoolClosed)),
        ] {
            expect_json(reply, 500, json!({"code":"internal_error"})).await;
        }
        for mobile in [false, true] {
            for (sql, status, code) in [
                (Some("K0001"), 409, "replay"),
                (Some("K0004"), 404, "not_found"),
                (Some("22023"), 400, "bad_request"),
                (Some("57014"), 500, "internal_error"),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(sql, mobile), status, json!({"code":code})).await;
            }
        }
        for (sql, code) in [("K0002", "idempotency_key_reused"), ("K0003", "id_taken")] {
            expect_json(failure(Some(sql), true), 409, json!({"code":code})).await;
        }
    }

    #[tokio::test]
    async fn checks_exact_task_receipts_for_creates_and_replays() {
        let cmd = parse(&envelope(true), true).unwrap();
        for replayed in [false, true] {
            let result =
                json!({"status":201,"result":{"taskId":ID.to_lowercase()},"replayed":replayed});
            expect_json(response(&cmd, Ok(result.clone())), 200, result.clone()).await;
            for (key, value) in [
                ("status", json!(200)),
                ("replayed", json!(1)),
                ("extra", Value::Null),
                ("result", json!({"id":ID.to_lowercase()})),
                ("result", json!({"taskId":PROJECT.to_lowercase()})),
                ("result", json!({"taskId":ID.to_lowercase(),"more":true})),
            ] {
                let mut invalid = result.clone();
                invalid[key] = value;
                expect_json(
                    response(&cmd, Ok(invalid)),
                    500,
                    json!({"code":"internal_error"}),
                )
                .await;
            }
        }
    }

    #[tokio::test]
    async fn web_returns_only_a_fresh_unwrapped_task_matching_the_request() {
        let cmd = parse(&envelope(false), false).unwrap();
        let task = json!({
            "id":ID.to_lowercase(),"projectId":PROJECT.to_lowercase(),"sectionId":null,"parentTaskId":null,
            "content":"Read @ home","description":"","priority":1,"labels":[],"due":null,
            "deadline":null,"duration":null,"childOrder":-9,"dayOrder":-1,"isCollapsed":false,
            "isUncompletable":false,"checked":false,"completedAt":null,
            "createdAt":"2026-01-01T00:00:00.123Z","updatedAt":"2026-01-01T00:00:00.123Z",
            "version":1,"subtasks":{"total":0,"done":0},"commentCount":0
        });
        expect_json(response(&cmd, Ok(task.clone())), 200, task.clone()).await;
        for (key, value) in [
            ("id", json!(ID)),
            ("projectId", json!(ID.to_lowercase())),
            ("content", json!("other")),
            ("priority", json!(4)),
            ("labels", json!(["extra"])),
            ("createdAt", json!("2026-01-01T00:00:00Z")),
            ("updatedAt", json!("2026-02-30T00:00:00.123Z")),
            ("childOrder", json!(2147483648_i64)),
            ("extra", Value::Null),
        ] {
            let mut invalid = task.clone();
            invalid[key] = value;
            expect_json(
                response(&cmd, Ok(invalid)),
                500,
                json!({"code":"internal_error"}),
            )
            .await;
        }
    }

    #[tokio::test]
    async fn only_bounded_post_creates_reach_the_writer_and_closed_pool_fails_closed() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(ID).unwrap(),
        }));
        for (mobile, uri) in [(false, "/api/tasks"), (true, "/api/v1/tasks")] {
            let mut body = envelope(mobile);
            body["data"]["description"] = json!("");
            let room = 8192 - body.to_string().len();
            for (method, length, status) in [
                ("PATCH", 0, 405),
                ("POST", room, 500),
                ("POST", room + 1, 413),
                ("POST", 0, 400),
            ] {
                body["data"]["description"] = json!("x".repeat(length));
                if status == 400 {
                    body["data"]["labels"] = json!(["work"]);
                }
                let req = Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let reply = app.clone().oneshot(req).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
