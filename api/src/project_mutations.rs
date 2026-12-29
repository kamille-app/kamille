//! Top-level project creation and metadata edits. Only the writer middleware
//! supplies identity. SQL owns the claim, Todoist and Inbox checks, and receipt.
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
        .route("/api/tasks/projects", post(write))
        .route("/api/tasks/projects/{id}", patch(write))
        .route("/api/v1/tasks/projects", post(write))
        .route("/api/v1/tasks/projects/{id}", patch(write))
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
    name: Option<String>,
    description: Option<String>,
    color: Option<String>,
    view_style: Option<String>,
    is_favorite: Option<bool>,
    is_collapsed: Option<bool>,
    expected_version: Option<f64>,
}

struct Command {
    action: &'static str,
    id: Option<Uuid>,
    data: Fields,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn normalized(value: &str, min: usize, max: usize) -> bool {
    !value.contains('\0')
        && js_trim(value) == value
        && (min..=max).contains(&value.encode_utf16().count())
}

fn color_valid(color: &str) -> bool {
    matches!(
        color,
        "berry_red"
            | "red"
            | "orange"
            | "yellow"
            | "olive_green"
            | "lime_green"
            | "green"
            | "mint_green"
            | "teal"
            | "sky_blue"
            | "light_blue"
            | "blue"
            | "grape"
            | "violet"
            | "lavender"
            | "magenta"
            | "salmon"
            | "charcoal"
            | "grey"
            | "taupe"
    )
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
        || data.color.as_deref().is_some_and(|s| !color_valid(s))
        || data
            .view_style
            .as_deref()
            .is_some_and(|s| !matches!(s, "list" | "board" | "calendar"))
        || data
            .expected_version
            .is_some_and(|v| v < 1.0 || v.fract() != 0.0)
    {
        return None;
    }

    let (action, id) = match *method {
        Method::POST
            if data.name.is_some()
                && data.id.is_some() == mobile
                && data.is_collapsed.is_none()
                && data.expected_version.is_none() =>
        {
            let id = if mobile {
                let id = parse_uuid(data.id.as_deref()?)?;
                if id.get_version() != Some(Version::Random) {
                    return None;
                }
                Some(id)
            } else {
                None
            };
            ("create", id)
        }
        Method::PATCH if data.id.is_none() && (!mobile || data.expected_version.is_some()) => {
            if data.name.is_none()
                && data.description.is_none()
                && data.color.is_none()
                && data.view_style.is_none()
                && data.is_favorite.is_none()
                && data.is_collapsed.is_none()
            {
                return None;
            }
            ("update", Some(parse_uuid(uri.path().rsplit('/').next()?)?))
        }
        _ => return None,
    };
    Some(Command {
        action,
        id,
        data,
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        // Mobile rollback or an explicit web handoff with its assertion retained.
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
                "private project mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn response(result: Result<Value, sqlx::Error>) -> Response {
    match result {
        Ok(value) if value == json!({"code":"unexecuted"}) => failure(Some("K0007")),
        Ok(value) if value.get("code").and_then(Value::as_str) == Some("version_conflict") => {
            (StatusCode::CONFLICT, Json(value)).into_response()
        }
        Ok(value) => Json(value).into_response(),
        Err(error) => failure(error.as_database_error().and_then(|e| e.code()).as_deref()),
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
        "SELECT public.kamille_api_write_task_project($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.id)
    .bind(cmd.data.name)
    .bind(cmd.data.description)
    .bind(cmd.data.color)
    .bind(cmd.data.view_style)
    .bind(cmd.data.is_favorite)
    .bind(cmd.data.is_collapsed)
    .bind(None::<bool>) // Reserved isArchived. Bun owns archive and restore.
    .bind(cmd.data.expected_version)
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
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-4412-A882-9719E66841CE";
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";

    fn envelope(mobile: bool, data: Value) -> Value {
        if mobile {
            json!({"key":KEY,"hash":"a9".repeat(32),"data":data})
        } else {
            json!({"data":data})
        }
    }

    fn parse(method: Method, mobile: bool, data: Value) -> Option<Command> {
        let client = if mobile { "/api/v1" } else { "/api" };
        let mut path = format!("{client}/tasks/projects");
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
    fn only_mobile_create_accepts_and_requires_a_v4_id() {
        let mut data = json!({"name":"Reading @ home","color":"berry_red","viewStyle":"board","isFavorite":false});
        let web = parse(Method::POST, false, data.clone()).unwrap();
        assert_eq!(web.action, "create");
        assert!(web.id.is_none() && web.key.is_none() && web.hash.is_none());
        assert_eq!(web.data.is_favorite, Some(false));
        assert!(web.data.description.is_none());
        assert!(parse(Method::POST, true, data.clone()).is_none());
        data["id"] = json!(KEY);
        assert!(parse(Method::POST, true, data.clone()).is_none());
        data["id"] = json!(ID);
        assert!(parse(Method::POST, false, data.clone()).is_none());
        let app = parse(Method::POST, true, data).unwrap();
        assert_eq!(app.id, parse_uuid(ID));
        assert_eq!(app.key, parse_uuid(KEY));
        assert_eq!(app.hash, Some("a9".repeat(32)));
        for data in [
            json!({"description":"x"}),
            json!({"name":"x","expectedVersion":1}),
            json!({"name":"x","isCollapsed":false}),
            json!({"name":"x","isArchived":false}),
            json!({"name":"x","parentProjectId":ID}),
            json!({"name":"x","childOrder":0}),
        ] {
            assert!(parse(Method::POST, false, data).is_none());
        }
    }

    #[test]
    fn patch_requires_a_change_and_mobile_also_requires_a_version() {
        for mobile in [false, true] {
            for data in [
                json!({}),
                json!({"expectedVersion":1}),
                json!({"expectedVersion":0,"name":"x"}),
                json!({"expectedVersion":1.5,"name":"x"}),
                json!({"expectedVersion":1,"id":ID,"name":"x"}),
            ] {
                assert!(parse(Method::PATCH, mobile, data).is_none());
            }
            for mut data in [
                json!({"description":""}),
                json!({"isFavorite":false}),
                json!({"isCollapsed":false}),
                json!({"viewStyle":"calendar"}),
                json!({"color":"taupe"}),
                json!({"name":"Work"}),
            ] {
                assert_eq!(
                    parse(Method::PATCH, mobile, data.clone()).is_some(),
                    !mobile
                );
                data["expectedVersion"] = json!(3000000000_i64);
                let edit = parse(Method::PATCH, mobile, data).unwrap();
                assert_eq!(edit.action, "update");
                assert_eq!(edit.id, parse_uuid(ID));
                assert_eq!(edit.data.expected_version, Some(3000000000.0));
            }
        }
        let clear = parse(
            Method::PATCH,
            false,
            json!({"description":"","isCollapsed":false}),
        )
        .unwrap();
        assert_eq!(clear.data.description.as_deref(), Some(""));
        assert_eq!(clear.data.is_collapsed, Some(false));
        assert_eq!(clear.data.is_favorite, None);
    }

    #[test]
    fn checks_canonical_text_and_enums() {
        let patch = |data| parse(Method::PATCH, false, data);
        assert!(
            patch(json!({"name":"💡".repeat(60),"description":"a\nb","viewStyle":"list"}))
                .is_some()
        );
        assert!(patch(json!({"name":"💡".repeat(60)+"x"})).is_none());
        assert!(patch(json!({"name":""})).is_none());
        for bad in [" ", "\u{feff}x", "x\u{a0}", "x\0y", "x\t"] {
            assert!(patch(json!({"name":bad})).is_none());
            assert!(patch(json!({"description":bad})).is_none());
        }
        for data in [
            json!({"color":"pink"}),
            json!({"viewStyle":"grid"}),
            json!({"isFavorite":0}),
            json!({"isCollapsed":"false"}),
        ] {
            assert!(patch(data).is_none());
        }
    }

    #[test]
    fn rejects_ambiguous_objects_and_mismatched_receipts() {
        let web = format!("/api/tasks/projects/{ID}").parse().unwrap();
        let app = format!("/api/v1/tasks/projects/{ID}").parse().unwrap();
        for raw in [
            r#"{"data":{"name":"x","name":"y"}}"#,
            r#"{"data":{"name":"x"},"data":{"name":"y"}}"#,
            r#"{"data":{"name":"x","description":null}}"#,
            r#"{"data":{"name":"x"},"key":null}"#,
            r#"{"data":{"name":"x","userId":"other"}}"#,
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
    async fn only_a_rolled_back_handoff_can_be_retried() {
        let web = response(Ok(json!({"code":"unexecuted"})));
        assert_eq!(web.status(), 204);
        assert_eq!(web.headers()["x-kamille-write"], "unexecuted");
        let handoff = failure(Some("K0007"));
        assert_eq!(handoff.status(), 204);
        assert_eq!(handoff.headers()["x-kamille-write"], "unexecuted");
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
    async fn preserves_sql_project_receipts_and_conflict_snapshots() {
        let project = json!({
            "id":ID.to_lowercase(),"name":"Reading","description":"","color":"charcoal",
            "parentProjectId":null,"viewStyle":"list","childOrder":-2,"defaultOrder":0,
            "isInbox":false,"isFavorite":false,"isCollapsed":false,"isArchived":true,
            "createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z",
            "version":2,"openTaskCount":0
        });
        let mut current = project.clone();
        let fields = current.as_object_mut().unwrap();
        for field in [
            "defaultOrder",
            "openTaskCount",
            "parentProjectId",
            "childOrder",
        ] {
            fields.remove(field);
        }
        current["parentId"] = Value::Null;
        current["order"] = json!(-2);
        for (status, value) in [
            (200, project),
            (
                200,
                json!({"status":201,"result":{"id":ID.to_lowercase()},"replayed":false}),
            ),
            (
                200,
                json!({"status":200,"result":{"id":ID.to_lowercase()},"replayed":true}),
            ),
            (409, json!({"code":"version_conflict","current":null})),
            (409, json!({"code":"version_conflict","current":current})),
        ] {
            let reply = response(Ok(value.clone()));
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
            let base = format!("{client}/tasks/projects");
            let path = format!("{base}/{ID}");
            let mut create = json!({"name":"Reading"});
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
                ("parentProjectId", Value::Null),
                ("parentId", json!(ID)),
                ("childOrder", json!(0)),
                ("defaultOrder", json!(1)),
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
                sized["description"] = json!("x".repeat(n));
                let reply = send("PATCH", &path, sized.clone()).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
