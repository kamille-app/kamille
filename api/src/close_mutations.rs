//! Versioned close and reopen for simple tasks. SQL owns eligibility,
//! completion history, the operation claim and mobile receipts.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::{DateTime, SecondsFormat};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::PREPARE, mutations::mobile_key, nutrition::js_trim, parse_uuid,
    write_auth::VerifiedWrite,
};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/{id}/close", post(write))
        .route("/api/tasks/{id}/reopen", post(write))
        .route("/api/v1/tasks/{id}/complete", post(write))
        .route("/api/v1/tasks/{id}/reopen", post(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Web {
    expected_version: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Mobile {
    expected_version: i32,
    key: String,
    hash: String,
}

struct Command {
    id: Uuid,
    close: bool,
    expected_version: i32,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Use the original signed path, without decoding or normalizing the target.
    let (path, action) = uri.path().rsplit_once('/')?;
    let (prefix, target) = path.rsplit_once('/')?;
    let id = parse_uuid(target)?;
    let close = match (prefix, action) {
        ("/api/tasks", "close") | ("/api/v1/tasks", "complete") => true,
        ("/api/tasks" | "/api/v1/tasks", "reopen") => false,
        _ => return None,
    };

    // Serde also accepts positional arrays for structs. Require an object
    // and decode directly from bytes so duplicate fields remain visible.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (expected_version, key, hash) = if prefix == "/api/v1/tasks" {
        let Mobile {
            expected_version,
            key,
            hash,
        } = serde_json::from_slice(body).ok()?;
        (expected_version, Some(mobile_key(&key, &hash)?), Some(hash))
    } else {
        let web: Web = serde_json::from_slice(body).ok()?;
        (web.expected_version, None, None)
    };
    if !(1..i32::MAX).contains(&expected_version) {
        return None;
    }
    Some(Command {
        id,
        close,
        expected_version,
        key,
        hash,
    })
}

fn normalized(value: &str, min: usize, max: usize) -> bool {
    !value.contains('\0')
        && js_trim(value) == value
        && (min..=max).contains(&value.encode_utf16().count())
}

fn utc_millis(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        s.len() == 24
            && !s.starts_with("0000")
            && DateTime::parse_from_rfc3339(s).is_ok_and(|dt| {
                dt.timestamp_subsec_millis() < 1000
                    && dt.to_rfc3339_opts(SecondsFormat::Millis, true) == s
            })
    })
}

fn int4(value: &Value) -> Option<i32> {
    i32::try_from(value.as_i64()?).ok()
}

// Reconstruct the exact public shape, including required nulls. The
// completion must describe the same task, project, content and instant.
fn web_reply(cmd: &Command, value: &Value) -> Option<Value> {
    let task = &value["task"];
    let project = parse_uuid(task["projectId"].as_str()?)?;
    let content = task["content"].as_str()?;
    let description = task["description"].as_str()?;
    let priority = int4(&task["priority"])?;
    let child_order = int4(&task["childOrder"])?;
    let day_order = int4(&task["dayOrder"])?;
    if !normalized(content, 1, 500)
        || !normalized(description, 0, 16000)
        || !(1..=4).contains(&priority)
        || !utc_millis(&task["createdAt"])
        || !utc_millis(&task["updatedAt"])
        || (cmd.close && !utc_millis(&task["completedAt"]))
    {
        return None;
    }
    let completed_at = if cmd.close {
        &task["completedAt"]
    } else {
        &Value::Null
    };
    let mut expected = json!({"task":{
        "id":cmd.id, "projectId":project, "sectionId":null, "parentTaskId":null,
        "content":content, "description":description, "priority":priority, "labels":[],
        "due":null, "deadline":null, "duration":null, "childOrder":child_order,
        "dayOrder":day_order, "isCollapsed":false, "isUncompletable":false,
        "checked":cmd.close, "completedAt":completed_at, "createdAt":task["createdAt"],
        "updatedAt":task["updatedAt"], "version":cmd.expected_version + 1,
        "subtasks":{"total":0,"done":0}, "commentCount":0
    }});
    if cmd.close {
        let id = parse_uuid(value["completion"]["id"].as_str()?)?;
        expected["completion"] = json!({
            "id":id, "taskId":cmd.id, "projectId":project, "content":content,
            "completedAt":completed_at, "due":null, "nextDue":null, "closed":true,
            "source":"app", "canUndo":true
        });
    }
    Some(expected)
}

fn mobile_reply(cmd: &Command, value: &Value) -> Option<Value> {
    let replayed = value["replayed"].as_bool()?;
    let mut result = json!({"taskId":cmd.id});
    if cmd.close {
        let id = value["result"].get("completionId")?;
        // Bun can store a null completion for an already-closed task.
        result["completionId"] = if replayed && id.is_null() {
            Value::Null
        } else {
            json!(parse_uuid(id.as_str()?)?)
        };
    }
    Some(json!({"status":200,"result":result,"replayed":replayed}))
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let expected = if cmd.key.is_some() {
        mobile_reply(cmd, &value)?
    } else {
        web_reply(cmd, &value)?
    };
    (value == expected).then(|| Json(value).into_response())
}

fn failure(code: Option<&str>, mobile: bool) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private task state change failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&uri, &body) else {
        return failure(Some("22023"), false);
    };
    let mobile = cmd.key.is_some();
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, mobile);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_task_state($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.id)
    .bind(cmd.close)
    .bind(cmd.expected_version)
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None, mobile);
            }
            return failure(code.as_deref(), mobile);
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None, mobile);
    };
    // Both clients retain the operation claim on handoff. Never signal
    // a safe retry through Bun when commit has an uncertain outcome.
    if tx.commit().await.is_err() {
        return failure(None, mobile);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
        middleware,
    };
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";
    const PROJECT: &str = "a54b8078-cfd0-4b42-93e5-d9eb86813b2d";
    const COMPLETION: &str = "d4f20b38-a1c8-403f-acf2-71c69afd019e";
    const NOW: &str = "2026-01-02T00:00:00.123Z";
    const ROUTES: [(&str, bool, bool); 4] = [
        ("/api/tasks/{id}/close", false, true),
        ("/api/tasks/{id}/reopen", false, false),
        ("/api/v1/tasks/{id}/complete", true, true),
        ("/api/v1/tasks/{id}/reopen", true, false),
    ];

    fn envelope(mobile: bool) -> Value {
        if mobile {
            json!({"expectedVersion":7,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"expectedVersion":7})
        }
    }

    fn parse(route: &str, id: &str, raw: &str) -> Option<Command> {
        let path = route.replace("{id}", id);
        let uri = format!("{path}?id={KEY}&close=false&expectedVersion=9")
            .parse()
            .unwrap();
        command(&uri, raw.as_bytes())
    }

    #[test]
    fn path_selects_client_target_and_action() {
        for (route, mobile, close) in ROUTES {
            let mut body = envelope(mobile);
            for version in [1, i32::MAX - 1] {
                body["expectedVersion"] = json!(version);
                let cmd = parse(route, ID, &body.to_string()).unwrap();
                assert_eq!(cmd.id.to_string(), ID.to_lowercase());
                assert_eq!(cmd.close, close);
                assert_eq!(cmd.expected_version, version);
                assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
                assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
            }
            assert!(parse(route, ID, &envelope(!mobile).to_string()).is_none());
            for id in [Uuid::nil(), Uuid::max()] {
                if mobile {
                    body["key"] = json!(id);
                }
                let cmd = parse(route, &id.to_string(), &body.to_string()).unwrap();
                assert_eq!(cmd.id, id);
                assert_eq!(cmd.key, mobile.then_some(id));
            }
        }
        for (route, mobile) in [
            ("/api/tasks/{id}/complete", false),
            ("/api/v1/tasks/{id}/close", true),
            ("/api/tasks/{id}/reopen/", false),
            ("/api/v1/tasks/{id}/%72eopen", true),
        ] {
            assert!(parse(route, ID, &envelope(mobile).to_string()).is_none());
        }
    }

    #[test]
    fn requires_exact_objects_valid_credentials_and_incrementable_int4_versions() {
        for (route, mobile, _) in ROUTES {
            let reject = |raw: &str| assert!(parse(route, ID, raw).is_none(), "{raw}");
            let valid = envelope(mobile);
            for raw in [
                "",
                "null",
                "{}",
                "{}{}",
                "[7]",
                &json!([7, KEY, "a9".repeat(32)]).to_string(),
            ] {
                reject(raw);
            }
            for (field, value) in valid.as_object().unwrap() {
                let mut bad = valid.clone();
                bad[field] = Value::Null;
                reject(&bad.to_string());
                bad.as_object_mut().unwrap().remove(field);
                reject(&bad.to_string());
                reject(&format!(
                    r#"{{"{field}":{value},{}"#,
                    &valid.to_string()[1..]
                ));
            }
            for field in [
                "userId",
                "taskId",
                "id",
                "operationId",
                "completedAt",
                "close",
                "today",
                "resetSubtasks",
                "endRecurrence",
                "data",
            ] {
                let mut bad = valid.clone();
                bad[field] = json!(true);
                reject(&bad.to_string());
            }
            for version in [
                json!(-1),
                json!(0),
                json!(1.5),
                json!("7"),
                json!(true),
                json!(i32::MAX),
                json!(2147483648_i64),
            ] {
                let mut bad = valid.clone();
                bad["expectedVersion"] = version;
                reject(&bad.to_string());
            }
            if mobile {
                for (field, bad) in [
                    ("key", KEY.replace('-', "")),
                    ("key", KEY.replace("509C", "909C")),
                    ("key", KEY.replace("B385", "C385")),
                    ("hash", "a".repeat(63)),
                    ("hash", "a".repeat(65)),
                    ("hash", "A".repeat(64)),
                    ("hash", "g".repeat(64)),
                ] {
                    let mut body = valid.clone();
                    body[field] = json!(bad);
                    reject(&body.to_string());
                }
            }
        }
    }

    fn web(close: bool) -> Value {
        let mut reply = json!({"task":{
            "id":ID.to_lowercase(),"projectId":PROJECT,"sectionId":null,"parentTaskId":null,
            "content":"Read","description":"","priority":4,"labels":[],
            "due":null,"deadline":null,"duration":null,"childOrder":i32::MIN,
            "dayOrder":i32::MAX,"isCollapsed":false,"isUncompletable":false,
            "checked":close,"completedAt":close.then_some(NOW),
            "createdAt":"2026-01-01T00:00:00.000Z","updatedAt":NOW,"version":8,
            "subtasks":{"total":0,"done":0},"commentCount":0
        }});
        if close {
            reply["completion"] = json!({
                "id":COMPLETION,"taskId":ID.to_lowercase(),"projectId":PROJECT,"content":"Read",
                "completedAt":NOW,"due":null,"nextDue":null,"closed":true,"source":"app","canUndo":true
            });
        }
        reply
    }

    fn receipt(close: bool, replayed: bool) -> Value {
        let mut value =
            json!({"status":200,"result":{"taskId":ID.to_lowercase()},"replayed":replayed});
        if close {
            value["result"]["completionId"] = json!(COMPLETION);
        }
        value
    }

    async fn expect_json(reply: Response, status: u16, value: Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        assert_eq!(
            to_bytes(reply.into_body(), 8192).await.unwrap(),
            value.to_string()
        );
    }

    fn check_fields(cmd: &Command, valid: &Value, path: &str) {
        for field in valid.pointer(path).unwrap().as_object().unwrap().keys() {
            let mut missing = valid.clone();
            missing
                .pointer_mut(path)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(field);
            assert!(checked_reply(cmd, missing).is_none(), "{path}/{field}");
        }
        let mut extra = valid.clone();
        extra.pointer_mut(path).unwrap()["private"] = Value::Null;
        assert!(checked_reply(cmd, extra).is_none(), "{path}");
    }

    #[tokio::test]
    async fn exact_web_task_and_matching_completion_are_required() {
        for (route, mobile, close) in ROUTES {
            let cmd = parse(route, ID, &envelope(mobile).to_string()).unwrap();
            let valid = web(close);
            if mobile {
                assert!(checked_reply(&cmd, valid).is_none());
                continue;
            }
            expect_json(
                checked_reply(&cmd, valid.clone()).unwrap(),
                200,
                valid.clone(),
            )
            .await;
            assert!(checked_reply(&cmd, web(!close)).is_none());
            for path in ["", "/task", "/task/subtasks"] {
                check_fields(&cmd, &valid, path);
            }
            for (field, bad) in [
                ("id", json!(ID)),
                ("id", json!(PROJECT)),
                ("projectId", json!(PROJECT.to_uppercase())),
                ("content", json!("")),
                ("content", json!(" x")),
                ("content", json!("x\0")),
                ("content", json!("💡".repeat(251))),
                ("description", json!("x\u{feff}")),
                ("description", json!("💡".repeat(8001))),
                ("priority", json!(0)),
                ("priority", json!(5)),
                ("priority", json!(1.5)),
                ("childOrder", json!(-2147483649_i64)),
                ("dayOrder", json!(2147483648_i64)),
                ("version", json!(7)),
                ("version", json!(9)),
                ("checked", json!(!close)),
                ("completedAt", json!((!close).then_some(NOW))),
                ("createdAt", json!("0000-01-01T00:00:00.000Z")),
                ("updatedAt", json!("2026-02-30T00:00:00.000Z")),
                ("createdAt", json!("2026-01-01T00:00:00Z")),
                ("labels", json!(["tag"])),
                ("subtasks", json!({"total":1,"done":0})),
                ("commentCount", json!(1)),
            ] {
                let mut wrong = valid.clone();
                wrong["task"][field] = bad;
                assert!(checked_reply(&cmd, wrong).is_none(), "{field}");
            }
            if !close {
                let mut extra = valid.clone();
                extra["completion"] = Value::Null;
                assert!(checked_reply(&cmd, extra).is_none());
                continue;
            }
            check_fields(&cmd, &valid, "/completion");
            for (field, bad) in [
                ("id", Value::Null),
                ("id", json!(COMPLETION.to_uppercase())),
                ("taskId", json!(PROJECT)),
                ("projectId", json!(COMPLETION)),
                ("content", json!("Other")),
                ("completedAt", json!("2026-01-02T00:00:00.124Z")),
                ("closed", json!(false)),
                ("source", json!("todoist")),
                ("canUndo", json!(false)),
                ("nextDue", json!({})),
            ] {
                let mut wrong = valid.clone();
                wrong["completion"][field] = bad;
                assert!(checked_reply(&cmd, wrong).is_none(), "{field}");
            }
            for time in ["2026-01-02T00:00:00.123+00:00", "2026-01-01T23:59:60.000Z"] {
                let mut wrong = valid.clone();
                wrong["task"]["completedAt"] = json!(time);
                wrong["completion"]["completedAt"] = json!(time);
                assert!(checked_reply(&cmd, wrong).is_none());
            }
        }
    }

    #[tokio::test]
    async fn only_replayed_mobile_close_allows_null_completion_id() {
        for (route, mobile, close) in ROUTES {
            let cmd = parse(route, ID, &envelope(mobile).to_string()).unwrap();
            for replayed in [false, true] {
                let valid = receipt(close, replayed);
                if !mobile {
                    assert!(checked_reply(&cmd, valid).is_none());
                    continue;
                }
                expect_json(
                    checked_reply(&cmd, valid.clone()).unwrap(),
                    200,
                    valid.clone(),
                )
                .await;
                check_fields(&cmd, &valid, "");
                check_fields(&cmd, &valid, "/result");
                assert!(checked_reply(&cmd, receipt(!close, replayed)).is_none());
                for (path, bad) in [
                    ("/status", json!(204)),
                    ("/status", json!("200")),
                    ("/replayed", json!(1)),
                    ("/result", Value::Null),
                    ("/result/taskId", json!(ID)),
                    ("/result/taskId", json!(PROJECT)),
                ] {
                    let mut wrong = valid.clone();
                    *wrong.pointer_mut(path).unwrap() = bad;
                    assert!(checked_reply(&cmd, wrong).is_none(), "{path}");
                }
                for id in [
                    json!(COMPLETION.to_uppercase()),
                    json!("invalid"),
                    json!(false),
                    Value::Null,
                ] {
                    let allowed = close && replayed && id.is_null();
                    let mut changed = valid.clone();
                    changed["result"]["completionId"] = id;
                    assert_eq!(checked_reply(&cmd, changed).is_some(), allowed);
                }
            }
        }
    }

    #[tokio::test]
    async fn only_exact_retained_claim_hands_off_on_either_client() {
        for (route, mobile, _) in ROUTES {
            let cmd = parse(route, ID, &envelope(mobile).to_string()).unwrap();
            for bad in [
                Value::Null,
                json!({}),
                json!({"code":"unexecuted","extra":null}),
                json!({"code":"version_conflict","current":null}),
                json!({"code":"not_found"}),
                json!({"unexecuted":true}),
            ] {
                assert!(checked_reply(&cmd, bad).is_none());
            }
            let reply = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
            assert_eq!(reply.status(), 204);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
        }
        for mobile in [false, true] {
            for (state, status, code) in [
                (Some("K0001"), 409, "replay"),
                (Some("K0004"), 404, "not_found"),
                (Some("22023"), 400, "bad_request"),
                (Some("K0007"), 500, "internal_error"),
                (Some("57014"), 500, "internal_error"),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(state, mobile), status, json!({"code":code})).await;
            }
        }
        expect_json(
            failure(Some("K0002"), true),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
        expect_json(
            failure(Some("K0002"), false),
            500,
            json!({"code":"internal_error"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_bounded_posts_with_raw_uuid_paths_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid(COMPLETION).unwrap(),
            }))
            .layer(middleware::from_fn(crate::observe));
        for (route, mobile, _) in ROUTES {
            let body = envelope(mobile).to_string();
            let room = 8192 - body.len();
            for (method, id, padding, status) in [
                ("PATCH", ID.to_owned(), 0, 405),
                ("POST", ID.replace('-', ""), 0, 400),
                ("POST", ID.replacen('7', "%37", 1), 0, 400),
                ("POST", ID.replace("5412", "9412"), 0, 400),
                ("POST", ID.replace("A882", "C882"), 0, 400),
                ("POST", ID.to_owned(), room + 1, 413),
                ("POST", ID.to_owned(), room, 500),
                ("POST", ID.to_lowercase(), 0, 500),
            ] {
                let request = Request::builder()
                    .method(method)
                    .uri(route.replace("{id}", &id))
                    .body(Body::from(format!("{body}{}", " ".repeat(padding))))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status(), status);
                assert_eq!(reply.headers()["x-kamille-route"], route);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
