//! Versioned task edits. Bun sends stored priorities. SQL locks the task and
//! returns the edited web task, a mobile receipt or a conflict under that lock.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::patch,
};
use chrono::{DateTime, SecondsFormat};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/{id}", patch(write))
        .route("/api/v1/tasks/{id}", patch(write))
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
    expected_version: f64,
    content: Option<String>,
    description: Option<String>,
    priority: Option<i32>,
}

struct Command {
    id: Uuid,
    data: Fields,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn normalized(value: &str, min: usize, max: usize) -> bool {
    !value.contains('\0')
        && js_trim(value) == value
        && (min..=max).contains(&value.encode_utf16().count())
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Parse the signed path without percent-decoding or rewriting the UUID.
    let (target, mobile) = match uri.path().strip_prefix("/api/v1/tasks/") {
        Some(id) => (id, true),
        None => (uri.path().strip_prefix("/api/tasks/")?, false),
    };
    let id = parse_uuid(target)?;
    // Serde accepts positional structs and null for optional fields. Decode
    // the original bytes again to catch duplicate keys in either object.
    let raw: Value = serde_json::from_slice(body).ok()?;
    for object in [&raw, raw.get("data")?] {
        if object.as_object()?.values().any(Value::is_null) {
            return None;
        }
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
    if data.expected_version < 1.0
        || data.expected_version.fract() != 0.0
        || (data.content.is_none() && data.description.is_none() && data.priority.is_none())
        || data
            .content
            .as_deref()
            .is_some_and(|s| !normalized(s, 1, 500))
        || data
            .description
            .as_deref()
            .is_some_and(|s| !normalized(s, 0, 16000))
        || !matches!(data.priority, None | Some(1..=4))
    {
        return None;
    }
    Some(Command {
        id,
        data,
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
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private task edit failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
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

// Only web success and mobile conflict carry a task. Check every field,
// including required nulls and the absence of private or expanded fields.
fn check_task(cmd: &Command, task: &Value) -> Option<()> {
    let mobile = cmd.key.is_some();
    let (text, order, counts, done) = if mobile {
        ("title", "order", "subtaskCount", "completed")
    } else {
        ("content", "childOrder", "subtasks", "done")
    };
    let project = parse_uuid(task["projectId"].as_str()?)?;
    let content = task[text].as_str()?;
    let description = task["description"].as_str()?;
    let priority = int4(&task["priority"])?;
    let child_order = int4(&task[order])?;
    let day_order = int4(&task["dayOrder"])?;
    let version = int4(&task["version"])?;
    let total = task[counts]["total"].as_u64()?;
    let completed = task[counts][done].as_u64()?;
    if !normalized(content, 1, 500)
        || !normalized(description, 0, 16000)
        || !(1..=4).contains(&priority)
        || version < 1
        || completed > total
        || !utc_millis(&task["createdAt"])
        || !utc_millis(&task["updatedAt"])
    {
        return None;
    }

    let data = &cmd.data;
    let expected = if mobile {
        if version == i32::MAX || f64::from(version) == data.expected_version {
            return None;
        }
        json!({
            "id":cmd.id, "projectId":project, "sectionId":null, "parentId":null,
            "title":content, "description":description, "priority":priority,
            "labels":[], "due":null, "deadline":null, "duration":null,
            "order":child_order, "dayOrder":day_order, "isCompletable":true,
            "isCompleted":false, "completedAt":null, "commentCount":0,
            "subtaskCount":{"total":total,"completed":completed},
            "createdAt":task["createdAt"], "updatedAt":task["updatedAt"], "version":version
        })
    } else {
        if f64::from(version) != data.expected_version + 1.0 {
            return None;
        }
        json!({
            "id":cmd.id, "projectId":project, "sectionId":null, "parentTaskId":null,
            "content":data.content.as_deref().unwrap_or(content),
            "description":data.description.as_deref().unwrap_or(description),
            "priority":data.priority.unwrap_or(priority), "labels":[], "due":null,
            "deadline":null, "duration":null, "childOrder":child_order, "dayOrder":day_order,
            "isCollapsed":false, "isUncompletable":false, "checked":false, "completedAt":null,
            "subtasks":{"total":total,"done":completed}, "commentCount":0,
            "createdAt":task["createdAt"], "updatedAt":task["updatedAt"], "version":version
        })
    };
    (*task == expected).then_some(())
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    let mobile = cmd.key.is_some();
    if !mobile && value == json!({"code":"unexecuted"}) {
        return Some(unexecuted());
    }
    if value["code"] == "version_conflict" {
        let current = value.get("current")?;
        if value.as_object()?.len() != 2 {
            return None;
        }
        if mobile {
            check_task(cmd, current)?;
        } else if !current.is_null() {
            return None;
        }
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }
    if mobile {
        let replayed = value["replayed"].as_bool()?;
        if value != json!({"status":200,"result":{"taskId":cmd.id},"replayed":replayed}) {
            return None;
        }
    } else {
        check_task(cmd, &value)?;
    }
    Some(Json(value).into_response())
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
        "SELECT public.kamille_api_write_task_update($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.id)
    .bind(cmd.data.content.as_deref())
    .bind(cmd.data.description.as_deref())
    .bind(cmd.data.priority)
    .bind(cmd.data.expected_version)
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    // A validated version conflict also commits its assertion claim.
    // No mobile receipt is recorded until an edit actually succeeds.
    let reply = match result {
        Ok(value) => {
            let Some(reply) = checked_reply(&cmd, value) else {
                let _ = tx.rollback().await;
                return failure(None, mobile);
            };
            reply
        }
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None, mobile);
            }
            return failure(code.as_deref(), mobile);
        }
    };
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
    };
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const PROJECT: &str = "a54b8078-cfd0-4b42-93e5-d9eb86813b2d";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn path(mobile: bool) -> Uri {
        let prefix = if mobile { "/api/v1" } else { "/api" };
        format!("{prefix}/tasks/{ID}?signed=1").parse().unwrap()
    }

    fn envelope(mobile: bool, data: Value) -> Value {
        if mobile {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(mobile: bool, data: Value) -> Option<Command> {
        command(&path(mobile), envelope(mobile, data).to_string().as_bytes())
    }

    #[test]
    fn accepts_partial_edits_empty_description_and_large_js_versions() {
        for mobile in [false, true] {
            let cmd = parse(mobile, json!({"expectedVersion":3e10,"description":""})).unwrap();
            assert_eq!(cmd.id.to_string(), ID.to_lowercase());
            assert_eq!(cmd.data.expected_version, 3e10);
            assert_eq!(cmd.data.description.as_deref(), Some(""));
            assert!(cmd.data.content.is_none() && cmd.data.priority.is_none());
            assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
            assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
            for p in 1..=4 {
                let cmd = parse(mobile, json!({"expectedVersion":1,"priority":p})).unwrap();
                assert_eq!(cmd.data.priority, Some(p));
                assert!(cmd.data.content.is_none() && cmd.data.description.is_none());
            }
        }
    }

    #[test]
    fn requires_exact_versioned_changes_and_canonical_utf16_text() {
        for mobile in [false, true] {
            for data in [
                json!({"content":"x"}),
                json!({"expectedVersion":1}),
                json!({"expectedVersion":0,"content":"x"}),
                json!({"expectedVersion":-1,"content":"x"}),
                json!({"expectedVersion":1.5,"content":"x"}),
                json!({"expectedVersion":"1","content":"x"}),
                json!({"expectedVersion":1,"content":""}),
            ] {
                assert!(parse(mobile, data).is_none());
            }
            for field in [
                "id",
                "projectId",
                "sectionId",
                "parentTaskId",
                "today",
                "labels",
                "due",
                "dayOrder",
                "checked",
                "order",
                "title",
                "version",
                "clientRequestId",
            ] {
                assert!(
                    parse(
                        mobile,
                        json!({"expectedVersion":2,"content":"x",(field):false})
                    )
                    .is_none()
                );
            }
            for bad in [
                json!(0),
                json!(5),
                json!(2.5),
                json!("3"),
                json!(true),
                Value::Null,
            ] {
                assert!(
                    parse(
                        mobile,
                        json!({"expectedVersion":2,"content":"x","priority":bad})
                    )
                    .is_none()
                );
            }
            for (field, limit) in [("content", 500), ("description", 16000)] {
                let valid = "💡".repeat(limit / 2);
                let accepts = |v| {
                    parse(mobile, json!({"expectedVersion":2,"priority":4,(field):v})).is_some()
                };
                assert!(accepts(json!(valid)));
                for invalid in [
                    json!(valid + "x"),
                    json!(" x"),
                    json!("x\u{a0}"),
                    json!("\u{feff}x"),
                    json!("x\0"),
                    Value::Null,
                ] {
                    assert!(!accepts(invalid));
                }
            }
        }
    }

    #[test]
    fn rejects_ambiguous_objects_wrong_client_and_invalid_receipts() {
        for raw in [
            r#"{"data":{"expectedVersion":1,"priority":1,"priority":2}}"#,
            r#"{"data":null,"data":{"expectedVersion":1,"content":"x"}}"#,
            r#"{"data":{"expectedVersion":1,"content":"\ud800"}}"#,
            r#"{"data":{"expectedVersion":1e999,"content":"x"}}"#,
            r#"{"data":{"expectedVersion":1,"content":"x"},"key":null}"#,
            r#"{"data":[1,"x","",2]}"#,
            r#"[{"expectedVersion":1,"content":"x"},null,null]"#,
        ] {
            assert!(command(&path(false), raw.as_bytes()).is_none());
        }
        let data = json!({"expectedVersion":1,"content":"x"});
        for mobile in [false, true] {
            let mut body = envelope(mobile, data.clone());
            assert!(command(&path(!mobile), body.to_string().as_bytes()).is_none());
            body["userId"] = json!("other");
            assert!(command(&path(mobile), body.to_string().as_bytes()).is_none());
        }
        for (field, value) in [
            ("key", KEY.replace('-', "")),
            ("hash", "A".repeat(64)),
            ("hash", "f".repeat(63)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = envelope(true, data.clone());
            body[field] = json!(value);
            assert!(command(&path(true), body.to_string().as_bytes()).is_none());
            body.as_object_mut().unwrap().remove(field);
            assert!(command(&path(true), body.to_string().as_bytes()).is_none());
        }
    }

    fn edit(mobile: bool) -> Command {
        parse(
            mobile,
            json!({"expectedVersion":7,"content":"Read","priority":4,"description":""}),
        )
        .unwrap()
    }

    fn task(mobile: bool) -> Value {
        let mut task = json!({
            "id":ID.to_lowercase(),"projectId":PROJECT,"sectionId":null,"description":"",
            "priority":4,"labels":[],"due":null,"deadline":null,"duration":null,
            "dayOrder":i32::MAX,"completedAt":null,"commentCount":0,
            "createdAt":"2026-01-01T00:00:00.123Z","updatedAt":"2026-01-02T00:00:00.000Z","version":8
        });
        let fields = if mobile {
            json!({"parentId":null,"title":"Prior","priority":1,"description":"Old",
                   "order":i32::MIN,"isCompletable":true,"isCompleted":false,
                   "subtaskCount":{"total":3,"completed":2}})
        } else {
            json!({"parentTaskId":null,"content":"Read","childOrder":i32::MIN,
                   "isCollapsed":false,"isUncompletable":false,"checked":false,
                   "subtasks":{"total":3,"done":2}})
        };
        task.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        task
    }

    fn conflict(current: Value) -> Value {
        json!({"code":"version_conflict","current":current})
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
    async fn validates_locked_mobile_conflicts_and_fresh_web_tasks() {
        for mobile in [false, true] {
            let cmd = edit(mobile);
            let wrap = |task| if mobile { conflict(task) } else { task };
            let expected = wrap(task(mobile));
            expect_json(
                checked_reply(&cmd, expected.clone()).unwrap(),
                if mobile { 409 } else { 200 },
                expected,
            )
            .await;
            let (counts, done, order) = if mobile {
                ("subtaskCount", "completed", "order")
            } else {
                ("subtasks", "done", "childOrder")
            };
            for (field, bad) in [
                ("id", json!(ID)),
                ("id", json!(PROJECT)),
                ("projectId", json!(PROJECT.to_uppercase())),
                ("version", json!(7)),
                ("version", json!(0)),
                ("version", json!(2147483648_i64)),
                ("description", json!(" leading")),
                ("priority", json!(5)),
                ("checked", json!(true)),
                ("createdAt", json!("2026-01-01T00:00:00Z")),
                ("updatedAt", json!("2026-02-30T00:00:00.123Z")),
                (order, json!(-2147483649_i64)),
                ("dayOrder", json!(2147483648_i64)),
                ("labels", json!(["tag"])),
                ("commentCount", json!(1)),
                ("extra", Value::Null),
                (counts, json!({"total":1,(done):2})),
                (counts, json!({"total":1,(done):-1})),
                (counts, json!({"total":1.5,(done):0})),
                (counts, json!({"total":2,(done):1,"more":1})),
            ] {
                let mut invalid = task(mobile);
                invalid[field] = bad;
                assert!(checked_reply(&cmd, wrap(invalid)).is_none(), "{field}");
            }
            let mut missing = task(mobile);
            missing.as_object_mut().unwrap().remove("due");
            assert!(checked_reply(&cmd, wrap(missing)).is_none());
            assert!(checked_reply(&cmd, wrap(task(!mobile))).is_none());
            assert!(checked_reply(&cmd, json!({"code":"version_conflict"})).is_none());
            let mut extra = conflict(if mobile { task(true) } else { Value::Null });
            extra["extra"] = Value::Null;
            assert!(checked_reply(&cmd, extra).is_none());
        }
        let web = edit(false);
        let empty = conflict(Value::Null);
        expect_json(
            checked_reply(&web, empty.clone()).unwrap(),
            409,
            empty.clone(),
        )
        .await;
        assert!(checked_reply(&edit(true), empty).is_none());
        assert!(checked_reply(&web, conflict(task(true))).is_none());
        for (field, bad) in [
            ("content", json!("Other")),
            ("description", json!("Old")),
            ("priority", json!(1)),
            ("version", json!(9)),
        ] {
            let mut wrong = task(false);
            wrong[field] = bad;
            assert!(checked_reply(&web, wrong).is_none());
        }
        let partial = parse(false, json!({"expectedVersion":7,"priority":4})).unwrap();
        assert!(checked_reply(&partial, task(false)).is_some());
    }

    #[tokio::test]
    async fn requires_an_exact_mobile_receipt_even_on_replay() {
        let cmd = edit(true);
        for replayed in [false, true] {
            let receipt =
                json!({"status":200,"result":{"taskId":ID.to_lowercase()},"replayed":replayed});
            expect_json(
                checked_reply(&cmd, receipt.clone()).unwrap(),
                200,
                receipt.clone(),
            )
            .await;
            for (field, bad) in [
                ("status", json!(201)),
                ("replayed", json!(0)),
                ("extra", Value::Null),
                ("result", json!({"taskId":ID})),
                ("result", json!({"taskId":PROJECT})),
                ("result", json!({"id":ID.to_lowercase()})),
                ("result", json!({"taskId":ID.to_lowercase(),"extra":true})),
            ] {
                let mut wrong = receipt.clone();
                wrong[field] = bad;
                assert!(checked_reply(&cmd, wrong).is_none());
            }
        }
    }

    #[tokio::test]
    async fn only_retained_web_claim_or_mobile_k0007_can_hand_off() {
        let marker = json!({"code":"unexecuted"});
        for reply in [
            checked_reply(&edit(false), marker.clone()).unwrap(),
            failure(Some("K0007"), true),
        ] {
            assert_eq!(reply.status(), 204);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
        }
        assert!(checked_reply(&edit(true), marker).is_none());
        assert!(checked_reply(&edit(false), json!({"code":"unexecuted","extra":1})).is_none());
        for mobile in [false, true] {
            for (sql, status, code) in [
                (Some("K0001"), 409, "replay"),
                (Some("K0004"), 404, "not_found"),
                (Some("22023"), 400, "bad_request"),
                (Some("K0003"), 500, "internal_error"),
                (Some("57014"), 500, "internal_error"),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(sql, mobile), status, json!({"code":code})).await;
            }
        }
        for state in ["K0007", "K0002"] {
            expect_json(
                failure(Some(state), false),
                500,
                json!({"code":"internal_error"}),
            )
            .await;
        }
        expect_json(
            failure(Some("K0002"), true),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_bounded_patch_with_a_raw_uuid_reaches_the_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(PROJECT).unwrap(),
        }));
        for mobile in [false, true] {
            let mut body = envelope(mobile, json!({"expectedVersion":7,"description":""}));
            let room = 8192 - body.to_string().len();
            for (method, id, length, status) in [
                ("POST", ID.to_owned(), 0, 405),
                ("PATCH", ID.replace('-', ""), 0, 400),
                ("PATCH", ID.replacen('7', "%37", 1), 0, 400),
                ("PATCH", ID.to_owned(), room + 1, 413),
                ("PATCH", ID.to_owned(), room, 500),
                ("PATCH", ID.to_lowercase(), 0, 500),
            ] {
                body["data"]["description"] = json!("x".repeat(length));
                let req = Request::builder()
                    .method(method)
                    .uri(path(mobile).to_string().replace(ID, &id))
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let reply = app.clone().oneshot(req).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
