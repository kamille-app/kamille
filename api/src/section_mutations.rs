//! Section creation with implicit order and non-moving metadata edits.
//! The signed writer supplies identity. SQL owns claims, locks and receipts.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/sections", post(write))
        .route("/api/tasks/sections/{id}", patch(write))
        .route("/api/v1/tasks/sections", post(write))
        .route("/api/v1/tasks/sections/{id}", patch(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    key: Option<String>,
    hash: Option<String>,
    data: Fields,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Fields {
    id: Option<String>,
    project_id: Option<String>,
    name: Option<String>,
    description: Option<String>,
    is_collapsed: Option<bool>,
    expected_version: Option<f64>,
}

struct Command {
    action: &'static str,
    id: Option<Uuid>,
    project_id: Option<Uuid>,
    data: Fields,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn normalized(value: &str, min: usize, max: usize) -> bool {
    !value.contains('\0')
        && js_trim(value) == value
        && (min..=max).contains(&value.encode_utf16().count())
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Serde accepts positional arrays for structs and null for Option.
    // Decode the original bytes again so duplicate keys are rejected too.
    let raw: Value = serde_json::from_slice(body).ok()?;
    for object in [&raw, raw.get("data")?] {
        if object.as_object()?.values().any(Value::is_null) {
            return None;
        }
    }
    let Envelope { key, hash, data } = serde_json::from_slice(body).ok()?;
    let mobile = uri.path().starts_with("/api/v1/");
    let key = match (mobile, key, &hash) {
        (false, None, None) => None,
        (true, Some(key), Some(hash))
            if hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            Some(parse_uuid(&key)?)
        }
        _ => return None,
    };
    if data.name.as_deref().is_some_and(|s| !normalized(s, 1, 120))
        || data
            .description
            .as_deref()
            .is_some_and(|s| !normalized(s, 0, 16000))
        || data
            .expected_version
            .is_some_and(|v| v < 1.0 || v.fract() != 0.0)
    {
        return None;
    }

    let (action, id, project_id) = match *method {
        Method::POST
            if data.name.is_some()
                && data.id.is_some() == mobile
                && data.is_collapsed.is_none()
                && data.expected_version.is_none() =>
        {
            let project_id = parse_uuid(data.project_id.as_deref()?)?;
            let id = if mobile {
                let id = parse_uuid(data.id.as_deref()?)?;
                if id.get_version() != Some(Version::Random) {
                    return None;
                }
                Some(id)
            } else {
                None
            };
            ("create", id, Some(project_id))
        }
        Method::PATCH
            if data.id.is_none()
                && data.project_id.is_none()
                && (!mobile
                    || (data.expected_version.is_some() && data.is_collapsed.is_none()))
                && (data.name.is_some()
                    || data.description.is_some()
                    || data.is_collapsed.is_some()) =>
        {
            let id = parse_uuid(uri.path().rsplit('/').next()?)?;
            ("update", Some(id), None)
        }
        _ => return None,
    };
    Some(Command {
        action,
        id,
        project_id,
        data,
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0007") => {
            return (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response();
        }
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private section mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn response(cmd: &Command, result: Result<Value, sqlx::Error>) -> Response {
    let mobile = cmd.key.is_some();
    match result {
        // Web can retain the replay claim after rolling back the section work.
        // Only this exact reply or a K0007 exception authorizes a handoff.
        Ok(value) if !mobile && value == json!({"code":"unexecuted"}) => failure(Some("K0007")),
        Ok(value) if value.get("code").is_some() => {
            if cmd.action == "update"
                && value["code"] == "version_conflict"
                && value.as_object().is_some_and(|obj| obj.len() == 2)
                && value.get("current").is_some_and(|current| {
                    if mobile {
                        current.is_object()
                    } else {
                        current.is_null()
                    }
                })
            {
                (StatusCode::CONFLICT, Json(value)).into_response()
            } else {
                failure(None)
            }
        }
        // Bun validates the complete section or receipt against the request.
        Ok(value) if value.is_object() => Json(value).into_response(),
        Ok(_) => failure(None),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            match code.as_deref() {
                Some("K0002") if !mobile => failure(None),
                Some("K0003") if cmd.action != "create" => failure(None),
                state => failure(state),
            }
        }
    }
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_task_section($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.id)
    .bind(cmd.project_id)
    .bind(cmd.data.name.as_deref())
    .bind(cmd.data.description.as_deref())
    .bind(cmd.data.is_collapsed)
    .bind(cmd.data.expected_version)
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
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";
    const PROJECT: &str = "3748A677-6EBD-52BE-8886-43757C4D0ABE";

    fn envelope(mobile: bool, data: Value) -> Value {
        if mobile {
            json!({"key":KEY,"hash":"a9".repeat(32),"data":data})
        } else {
            json!({"data":data})
        }
    }

    fn parse(method: Method, mobile: bool, data: Value) -> Option<Command> {
        let client = if mobile { "/api/v1" } else { "/api" };
        let mut path = format!("{client}/tasks/sections");
        if method == Method::PATCH {
            path.push_str(&format!("/{ID}?ignored=1"));
        }
        command(
            &method,
            &path.parse().unwrap(),
            envelope(mobile, data).to_string().as_bytes(),
        )
    }

    #[test]
    fn create_requires_a_project_and_only_mobile_supplies_a_v4_section_id() {
        let mut data = json!({"projectId":PROJECT,"name":"Reading @ home"});
        let web = parse(Method::POST, false, data.clone()).unwrap();
        assert_eq!(web.action, "create");
        assert_eq!(web.project_id, parse_uuid(PROJECT));
        assert!(web.id.is_none() && web.key.is_none() && web.hash.is_none());
        assert!(web.data.description.is_none());
        assert!(parse(Method::POST, true, data.clone()).is_none());
        data["id"] = json!(KEY);
        assert!(parse(Method::POST, true, data.clone()).is_none());
        data["id"] = json!(ID);
        data["description"] = json!("");
        assert!(parse(Method::POST, false, data.clone()).is_none());
        let app = parse(Method::POST, true, data).unwrap();
        assert_eq!(app.id.unwrap().to_string(), ID.to_lowercase());
        assert_eq!(app.project_id.unwrap().to_string(), PROJECT.to_lowercase());
        assert_eq!(app.key, parse_uuid(KEY));
        assert_eq!(app.hash, Some("a9".repeat(32)));
        assert_eq!(app.data.description.as_deref(), Some(""));
        for mobile in [false, true] {
            for mut data in [
                json!({"projectId":PROJECT}),
                json!({"name":"x"}),
                json!({"name":"x","projectId":"bad"}),
                json!({"name":"x","projectId":PROJECT,"expectedVersion":1}),
                json!({"name":"x","projectId":PROJECT,"isCollapsed":false}),
                json!({"name":"x","projectId":PROJECT,"isArchived":false}),
                json!({"name":"x","projectId":PROJECT,"sectionOrder":0}),
                json!({"name":"x","projectId":PROJECT,"order":0}),
            ] {
                if mobile {
                    data["id"] = json!(ID);
                }
                assert!(parse(Method::POST, mobile, data).is_none());
            }
        }
    }

    #[test]
    fn only_web_can_collapse_or_omit_a_version() {
        for mobile in [false, true] {
            for data in [
                json!({}),
                json!({"expectedVersion":1}),
                json!({"expectedVersion":0,"name":"x"}),
                json!({"expectedVersion":1.5,"name":"x"}),
                json!({"expectedVersion":"1","name":"x"}),
                json!({"expectedVersion":1,"id":ID,"name":"x"}),
                json!({"expectedVersion":1,"isCollapsed":"false"}),
            ] {
                assert!(parse(Method::PATCH, mobile, data).is_none());
            }
            for mut data in [json!({"description":""}), json!({"name":"Work"})] {
                assert_eq!(
                    parse(Method::PATCH, mobile, data.clone()).is_some(),
                    !mobile
                );
                data["expectedVersion"] = json!(3000000000_i64);
                let edit = parse(Method::PATCH, mobile, data).unwrap();
                assert_eq!(edit.action, "update");
                assert_eq!(edit.id, parse_uuid(ID));
                assert_eq!(edit.project_id, None);
                assert_eq!(edit.data.expected_version, Some(3000000000.0));
            }
        }
        for collapsed in [false, true] {
            let data = json!({"isCollapsed":collapsed});
            let edit = parse(Method::PATCH, false, data).unwrap();
            assert_eq!(edit.data.is_collapsed, Some(collapsed));
            let mixed = json!({"description":"","isCollapsed":collapsed,"expectedVersion":1});
            assert!(parse(Method::PATCH, true, mixed.clone()).is_none());
            let clear = parse(Method::PATCH, false, mixed).unwrap();
            assert_eq!(clear.data.description.as_deref(), Some(""));
            assert_eq!(clear.data.is_collapsed, Some(collapsed));
        }
    }

    #[test]
    fn checks_canonical_text_in_utf16_units() {
        let patch = |data| parse(Method::PATCH, false, data);
        assert!(patch(json!({"name":"💡".repeat(60),"description":"a\nb"})).is_some());
        assert!(patch(json!({"name":"💡".repeat(60)+"x"})).is_none());
        assert!(patch(json!({"name":""})).is_none());
        assert!(normalized(&"💡".repeat(8000), 0, 16000));
        assert!(!normalized(&"💡".repeat(8001), 0, 16000));
        for bad in [" ", "\u{feff}x", "x\u{a0}", "x\0y", "x\t"] {
            assert!(patch(json!({"name":bad})).is_none());
            assert!(patch(json!({"description":bad})).is_none());
        }
    }

    #[test]
    fn rejects_ambiguous_objects_and_mismatched_receipts() {
        let web = format!("/api/tasks/sections/{ID}").parse().unwrap();
        let app = format!("/api/v1/tasks/sections/{ID}").parse().unwrap();
        for raw in [
            r#"{"data":{"name":"x","name":"y"}}"#,
            r#"{"data":{"name":"x"},"data":{"name":"y"}}"#,
            r#"{"data":{"name":"x","description":null}}"#,
            r#"{"data":{"name":"x"},"key":null}"#,
            r#"{"data":{"name":"x","userId":"other"}}"#,
            r#"{"data":{"name":"x"},"userId":"other"}"#,
            r#"{"data":{"name":"x","expectedVersion":1e400}}"#,
            r#"{"data":{"name":"\ud800"}}"#,
            r#"{"data":[]}"#,
            r#"[null,null,{"name":"x"}]"#,
        ] {
            assert!(command(&Method::PATCH, &web, raw.as_bytes()).is_none());
        }
        let data = json!({"name":"x","expectedVersion":1});
        for (uri, body) in [
            (&web, envelope(true, data.clone())),
            (&app, envelope(false, data.clone())),
        ] {
            assert!(command(&Method::PATCH, uri, body.to_string().as_bytes()).is_none());
        }
        for (field, invalid) in [
            ("key", "invalid".into()),
            ("hash", "A".repeat(64)),
            ("hash", "a".repeat(63)),
        ] {
            let mut body = envelope(true, data.clone());
            body[field] = json!(invalid);
            assert!(command(&Method::PATCH, &app, body.to_string().as_bytes()).is_none());
        }
    }

    #[tokio::test]
    async fn only_k0007_or_an_exact_web_handoff_can_be_retried() {
        let data = json!({"name":"Work","expectedVersion":1});
        let web = parse(Method::PATCH, false, data.clone()).unwrap();
        let app = parse(Method::PATCH, true, data).unwrap();
        for reply in [
            failure(Some("K0007")),
            response(&web, Ok(json!({"code":"unexecuted"}))),
        ] {
            assert_eq!(reply.status(), 204);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 1024).await.unwrap().is_empty());
        }
        for (cmd, invalid) in [
            (&app, json!({"code":"unexecuted"})),
            (&web, json!({"code":"unexecuted","id":ID})),
            (&web, json!({"code":"version_conflict"})),
            (&app, json!({"code":"version_conflict","current":null})),
            (&web, json!({"code":"replay"})),
            (&web, Value::Null),
        ] {
            let reply = response(cmd, Ok(invalid));
            assert_eq!(reply.status(), 500);
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
        for (sql, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0002"), 409, "idempotency_key_reused"),
            (Some("K0003"), 409, "id_taken"),
            (Some("K0004"), 404, "not_found"),
            (Some("22023"), 400, "bad_request"),
            (Some("57014"), 500, "internal_error"),
            (None, 500, "internal_error"),
        ] {
            let reply = failure(sql);
            assert_eq!(reply.status(), status);
            assert!(!reply.headers().contains_key("x-kamille-write"));
            assert_eq!(
                to_bytes(reply.into_body(), 1024).await.unwrap(),
                json!({"code":code}).to_string()
            );
        }
    }

    #[tokio::test]
    async fn preserves_sections_mobile_receipts_and_version_conflicts() {
        let create = parse(
            Method::POST,
            true,
            json!({"id":ID,"projectId":PROJECT,"name":"Reading"}),
        )
        .unwrap();
        let data = json!({"name":"Reading","expectedVersion":1});
        let web = parse(Method::PATCH, false, data.clone()).unwrap();
        let app = parse(Method::PATCH, true, data).unwrap();
        let section = json!({
            "id":ID.to_lowercase(),"projectId":PROJECT.to_lowercase(),"name":"Reading",
            "description":"","sectionOrder":-2,"isCollapsed":false,"isArchived":false,
            "createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z",
            "version":2
        });
        let mut current = section.clone();
        let fields = current.as_object_mut().unwrap();
        fields.remove("isCollapsed");
        let order = fields.remove("sectionOrder").unwrap();
        current["order"] = order;
        let receipt = |status, replayed| json!({"status":status,"result":{"id":ID.to_lowercase()},"replayed":replayed});
        for (cmd, status, value) in [
            (&web, 200, section),
            (&create, 200, receipt(201, false)),
            (&create, 200, receipt(201, true)),
            (&app, 200, receipt(200, false)),
            (&app, 200, receipt(200, true)),
            (&web, 409, json!({"code":"version_conflict","current":null})),
            (
                &app,
                409,
                json!({"code":"version_conflict","current":current}),
            ),
        ] {
            let reply = response(cmd, Ok(value.clone()));
            assert_eq!(reply.status(), status);
            assert!(!reply.headers().contains_key("x-kamille-write"));
            assert_eq!(
                to_bytes(reply.into_body(), 1024).await.unwrap(),
                value.to_string()
            );
        }
    }

    #[tokio::test]
    async fn dispatches_only_supported_commands_and_never_retries_a_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(ID).unwrap(),
        }));
        for mobile in [false, true] {
            let client = if mobile { "/api/v1" } else { "/api" };
            let base = format!("{client}/tasks/sections");
            let path = format!("{base}/{ID}");
            let mut create = json!({"projectId":PROJECT,"name":"Reading"});
            if mobile {
                create["id"] = json!(ID);
            }
            let edit = json!({"name":"New","expectedVersion":1});
            let send = |method: &str, uri: &str, data: Value| {
                let req = Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::from(envelope(mobile, data).to_string()))
                    .unwrap();
                app.clone().oneshot(req)
            };
            for (method, uri, data, status) in [
                ("POST", &base, create, 500),
                ("PATCH", &path, edit.clone(), 500),
                (
                    "PATCH",
                    &format!("{base}/{}", ID.to_lowercase()),
                    edit.clone(),
                    500,
                ),
                ("PATCH", &format!("{base}/invalid"), edit.clone(), 400),
                ("DELETE", &path, json!({}), 405),
            ] {
                let reply = send(method, uri, data).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
            for (key, value) in [
                ("isArchived", json!(true)),
                ("isArchived", json!(false)),
                ("projectId", json!(PROJECT)),
                ("sectionOrder", json!(0)),
                ("order", json!(2)),
            ] {
                let mut mixed = edit.clone();
                mixed[key] = value;
                let reply = send("PATCH", &path, mixed).await.unwrap();
                assert_eq!(reply.status(), 400);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
            let mut sized = json!({"description":"","expectedVersion":1});
            let room = 8192 - envelope(mobile, sized.clone()).to_string().len();
            for (n, status) in [(room, 500), (room + 1, 413)] {
                sized["description"] = json!("é".repeat(n / 2) + &"x".repeat(n % 2));
                let reply = send("PATCH", &path, sized.clone()).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
