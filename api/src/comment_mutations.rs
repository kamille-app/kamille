//! Workout comments. Bun owns presentation and notifications. The signed path
//! selects the parent and existing comment, and SQL rechecks access under lock.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, patch, post},
};
use chrono::NaiveDateTime;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{
    activity_stats::iso, database::PREPARE, mutations::mobile_key, nutrition::js_trim, parse_uuid,
    write_auth::VerifiedWrite,
};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/activities/{id}/comments", post(write))
        .route("/api/activities/{id}/comments/{commentId}", delete(write))
        .route("/api/v1/posts/{postId}/comments", post(write))
        .route("/api/v1/posts/{postId}/comments/{commentId}", patch(write))
        .route("/api/v1/posts/{postId}/comments/{commentId}", delete(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    WebCreate,
    MobileCreate,
    Edit,
    // Both deletes use the operation claim alone, including on mobile.
    Delete,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::WebCreate | Self::MobileCreate => "create",
            Self::Edit => "edit",
            Self::Delete => "delete",
        }
    }

    fn keyed(self) -> bool {
        matches!(self, Self::MobileCreate | Self::Edit)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    id: Option<String>,
    body: Option<String>,
    previous: Option<String>,
    key: Option<String>,
    hash: Option<String>,
}

struct Command {
    action: Action,
    activity: Uuid,
    comment: Uuid,
    body: Option<String>,
    previous: Option<String>,
    key: Option<Uuid>,
    hash: Option<String>,
}

// Match the same raw workout segments as likes. Never decode a second time
// or let query parameters replace an ID from the signed path.
fn workout(post: &str) -> Option<Uuid> {
    let (prefix, id) = post.split_at_checked(post.len().checked_sub(36)?)?;
    if !prefix.eq_ignore_ascii_case("workout:") && !prefix.eq_ignore_ascii_case("workout%3a") {
        return None;
    }
    parse_uuid(id)
}

fn valid_text(text: &str) -> bool {
    !text.contains('\0') && (1..=2000).contains(&text.encode_utf16().count())
}

fn command(method: &Method, uri: &Uri, bytes: &[u8]) -> Option<Command> {
    let parts = uri.path().split('/').collect::<Vec<_>>();
    let (action, activity, target) = match (method, parts.as_slice()) {
        (&Method::POST, ["", "api", "activities", id, "comments"]) => {
            (Action::WebCreate, parse_uuid(id)?, None)
        }
        (&Method::DELETE, ["", "api", "activities", id, "comments", comment]) => {
            (Action::Delete, parse_uuid(id)?, Some(parse_uuid(comment)?))
        }
        (&Method::POST, ["", "api", "v1", "posts", post, "comments"]) => {
            (Action::MobileCreate, workout(post)?, None)
        }
        (&Method::PATCH, ["", "api", "v1", "posts", post, "comments", comment]) => {
            (Action::Edit, workout(post)?, Some(parse_uuid(comment)?))
        }
        (&Method::DELETE, ["", "api", "v1", "posts", post, "comments", comment]) => {
            (Action::Delete, workout(post)?, Some(parse_uuid(comment)?))
        }
        _ => return None,
    };

    // Serde permits positional structs and folds null into None. Decode the
    // original bytes after checking shape so duplicate keys still fail.
    let raw: Value = serde_json::from_slice(bytes).ok()?;
    if raw.as_object()?.values().any(Value::is_null) {
        return None;
    }
    let Envelope {
        id,
        body,
        previous,
        key,
        hash,
    } = serde_json::from_slice(bytes).ok()?;
    let comment = match (target, id) {
        (Some(comment), None) => comment,
        (None, Some(s)) => {
            let id = parse_uuid(&s)?;
            if id.get_version() != Some(Version::Random) || id.to_string() != s {
                return None;
            }
            id
        }
        _ => return None,
    };
    let key = match (action.keyed(), key, hash.as_deref()) {
        (true, Some(key), Some(hash)) => Some(mobile_key(&key, hash)?),
        (false, None, None) => None,
        _ => return None,
    };
    // A previous version may have been written on the web. Preserve its
    // whitespace for the byte-for-byte comparison under the comment lock.
    if body.is_none() != (action == Action::Delete)
        || body
            .as_deref()
            .is_some_and(|s| !valid_text(s) || (action.keyed() && js_trim(s) != s))
        || previous
            .as_deref()
            .is_some_and(|s| action != Action::Edit || !valid_text(s))
    {
        return None;
    }
    Some(Command {
        action,
        activity,
        comment,
        body,
        previous,
        key,
        hash,
    })
}

fn utc_millis(text: &str) -> bool {
    text.len() == 24
        && !text.starts_with("0000")
        && !text.contains(":60.")
        && NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.3fZ")
            .is_ok_and(|at| iso(at) == text)
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let expected = match cmd.action {
        Action::MobileCreate | Action::Edit => {
            let status = if cmd.action == Action::MobileCreate {
                201
            } else {
                200
            };
            let replayed = value["replayed"].as_bool()?;
            json!({"status":status,"result":{"id":cmd.comment},"replayed":replayed})
        }
        Action::WebCreate => {
            let owner = value["ownerId"].as_str()?;
            let author = value.get("authorName")?;
            let created = value["createdAt"].as_str()?;
            let count = i32::try_from(value["commentsCount"].as_u64()?).ok()?;
            if js_trim(owner).is_empty()
                || !(author.is_null() || author.is_string())
                || !utc_millis(created)
                || count == 0
            {
                return None;
            }
            json!({"id":cmd.comment,"ownerId":owner,"authorName":author,"createdAt":created,"commentsCount":count})
        }
        Action::Delete => {
            let count = i32::try_from(value["commentsCount"].as_u64()?).ok()?;
            json!({"commentsCount":count})
        }
    };
    (value == expected).then(|| Json(value).into_response())
}

fn failure(state: Option<&str>, action: Action) -> Response {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "invalid"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if action.keyed() => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") if action == Action::MobileCreate => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") if matches!(action, Action::Edit | Action::Delete) => {
            (StatusCode::NOT_FOUND, "not_found")
        }
        Some("K0006") => (StatusCode::NOT_FOUND, "post_not_found"),
        Some("K0009") if action == Action::Delete => (StatusCode::FORBIDDEN, "forbidden"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private workout comment write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code}))).into_response()
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return (StatusCode::BAD_REQUEST, Json(json!({"code":"invalid"}))).into_response();
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, cmd.action);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_comment($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action.name())
    .bind(cmd.activity)
    .bind(cmd.comment)
    .bind(cmd.body.as_deref())
    .bind(cmd.previous.as_deref())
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
                return failure(None, cmd.action);
            }
            return failure(code.as_deref(), cmd.action);
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None, cmd.action);
    };
    // Even a handoff must retain the signed operation claim. An ambiguous
    // commit is never permission for Bun to try the mutation again.
    if tx.commit().await.is_err() {
        return failure(None, cmd.action);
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

    const ACTIVITY: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const EXISTING: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";
    const NEW: &str = "d4f20b38-a1c8-403f-acf2-71c69afd019e";
    const KEY: &str = "AA668E3D-36A1-54A4-AEEC-75E72EB4D330";
    const CASES: [(Method, &str, Action); 5] = [
        (
            Method::POST,
            "/api/activities/{id}/comments",
            Action::WebCreate,
        ),
        (
            Method::DELETE,
            "/api/activities/{id}/comments/{commentId}",
            Action::Delete,
        ),
        (
            Method::POST,
            "/api/v1/posts/{postId}/comments",
            Action::MobileCreate,
        ),
        (
            Method::PATCH,
            "/api/v1/posts/{postId}/comments/{commentId}",
            Action::Edit,
        ),
        (
            Method::DELETE,
            "/api/v1/posts/{postId}/comments/{commentId}",
            Action::Delete,
        ),
    ];

    fn path(route: &str) -> String {
        let path = route
            .replace("{id}", ACTIVITY)
            .replace("{postId}", &format!("WORKOUT%3A{ACTIVITY}"))
            .replace("{commentId}", EXISTING);
        format!("{path}?id={KEY}&commentId={KEY}")
    }

    fn envelope(action: Action) -> Value {
        match action {
            Action::WebCreate => json!({"id":NEW,"body":"  hello\n"}),
            Action::MobileCreate => {
                json!({"id":NEW,"body":"hello","key":KEY,"hash":"a9".repeat(32)})
            }
            Action::Edit => {
                json!({"body":"hello","previous":"  hello\n","key":KEY,"hash":"a9".repeat(32)})
            }
            Action::Delete => json!({}),
        }
    }

    fn parse(method: &Method, path: &str, body: &Value) -> Option<Command> {
        command(method, &path.parse().unwrap(), body.to_string().as_bytes())
    }

    #[test]
    fn binds_all_five_actions_to_the_raw_signed_path() {
        for (method, route, action) in CASES {
            let path = path(route);
            let body = envelope(action);
            let cmd = parse(&method, &path, &body).unwrap();
            assert_eq!(cmd.action, action);
            assert_eq!(cmd.activity, parse_uuid(ACTIVITY).unwrap());
            let id = if method == Method::POST {
                NEW
            } else {
                EXISTING
            };
            assert_eq!(cmd.comment, parse_uuid(id).unwrap());
            assert_eq!(cmd.body.as_deref(), body["body"].as_str());
            assert_eq!(cmd.previous.as_deref(), body["previous"].as_str());
            assert_eq!(cmd.key, action.keyed().then(|| parse_uuid(KEY).unwrap()));
            assert_eq!(cmd.hash, action.keyed().then(|| "a9".repeat(32)));
            assert!(parse(&Method::PUT, &path, &body).is_none());
            for id in [ACTIVITY, EXISTING] {
                if !path.contains(id) {
                    continue;
                }
                for bad in [
                    id.replace('-', ""),
                    id.replace("-5", "-9"),
                    format!("%2F{id}"),
                    format!("{id}/extra"),
                ] {
                    assert!(
                        parse(&method, &path.replace(id, &bad), &body).is_none(),
                        "{bad}"
                    );
                }
            }
            if route.contains("{postId}") {
                for prefix in ["workout:", "WoRkOuT%3a"] {
                    assert!(parse(&method, &path.replace("WORKOUT%3A", prefix), &body).is_some());
                }
                for prefix in ["", "book:", "workout%253A", "workout%2F", "workout::"] {
                    assert!(parse(&method, &path.replace("WORKOUT%3A", prefix), &body).is_none());
                }
            } else {
                assert!(parse(&Method::PATCH, &path, &envelope(Action::Edit)).is_none());
            }
        }
    }

    #[test]
    fn rejects_ambiguous_or_cross_client_envelopes_and_untrusted_identity() {
        for (method, route, action) in CASES {
            let path = path(route);
            let uri = path.parse().unwrap();
            let valid = envelope(action);
            let raw = valid.to_string();
            for bad in ["", "null", "[]", "{}{}", r#"["id","body",null,null,null]"#] {
                assert!(command(&method, &uri, bad.as_bytes()).is_none());
            }
            for field in [
                "userId",
                "ownerId",
                "activityId",
                "commentId",
                "authorName",
                "version",
                "action",
                "notification",
            ] {
                let mut bad = valid.clone();
                bad[field] = json!(KEY);
                assert!(parse(&method, &path, &bad).is_none());
            }
            for field in ["id", "body", "key", "hash", "previous"] {
                let mut bad = valid.clone();
                bad[field] = Value::Null;
                assert!(parse(&method, &path, &bad).is_none());
                if let Some(value) = valid.get(field) {
                    let dup = format!(r#"{{"{field}":{value},{}"#, &raw[1..]);
                    assert!(command(&method, &uri, dup.as_bytes()).is_none());
                    bad.as_object_mut().unwrap().remove(field);
                    assert_eq!(parse(&method, &path, &bad).is_some(), field == "previous");
                } else {
                    bad[field] = json!(NEW);
                    assert!(parse(&method, &path, &bad).is_none());
                }
            }
            if action != Action::Delete {
                let dup = raw.replacen('{', r#"{"\u0062ody":"hello","#, 1);
                assert!(command(&method, &uri, dup.as_bytes()).is_none());
            }
            if method == Method::POST {
                for id in [
                    NEW.to_uppercase(),
                    ACTIVITY.to_lowercase(),
                    NEW.replace("acf2", "ccf2"),
                    Uuid::nil().to_string(),
                ] {
                    let mut bad = valid.clone();
                    bad["id"] = json!(id);
                    assert!(parse(&method, &path, &bad).is_none());
                }
                let other = if action.keyed() {
                    Action::WebCreate
                } else {
                    Action::MobileCreate
                };
                assert!(parse(&method, &path, &envelope(other)).is_none());
            }
            if action.keyed() {
                for (field, bad) in [
                    ("key", KEY.replace('-', "")),
                    ("key", KEY.replace("54A4", "94A4")),
                    ("hash", "a".repeat(63)),
                    ("hash", "a".repeat(65)),
                    ("hash", "A".repeat(64)),
                    ("hash", "g".repeat(64)),
                ] {
                    let mut input = valid.clone();
                    input[field] = json!(bad);
                    assert!(parse(&method, &path, &input).is_none());
                }
            }
        }
    }

    #[test]
    fn counts_utf16_units_and_only_requires_trimmed_new_mobile_text() {
        for (method, route, action) in CASES {
            let path = path(route);
            let mut input = envelope(action);
            for field in ["body", "previous"] {
                if input.get(field).is_none() {
                    continue;
                }
                for text in ["", "a\0b", &("🍎".repeat(1000) + "!")] {
                    input[field] = json!(text);
                    assert!(parse(&method, &path, &input).is_none());
                }
                for text in ["🍎".repeat(1000), "\u{85}hi\u{85}".to_owned()] {
                    input[field] = json!(text);
                    assert!(parse(&method, &path, &input).is_some());
                }
                for text in [" ", "\u{feff}hi", "hi\u{a0}", "\nhi"] {
                    input[field] = json!(text);
                    assert_eq!(
                        parse(&method, &path, &input).is_some(),
                        field == "previous" || action == Action::WebCreate
                    );
                }
                input[field] = json!("replace_me");
                for bad in [r#"\ud800"#, r#"\udc00"#] {
                    let raw = input.to_string().replace("replace_me", bad);
                    assert!(command(&method, &path.parse().unwrap(), raw.as_bytes()).is_none());
                }
                input[field] = json!("ok");
            }
        }
    }

    async fn expect_json(reply: Response, status: u16, expected: Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        assert_eq!(
            to_bytes(reply.into_body(), 8192).await.unwrap(),
            expected.to_string()
        );
    }

    #[tokio::test]
    async fn checks_exact_snapshots_counts_and_receipts_before_commit() {
        for (method, route, action) in CASES {
            let cmd = parse(&method, &path(route), &envelope(action)).unwrap();
            for replayed in [true, false] {
                let valid = match action {
                    Action::WebCreate => json!({
                        "id":NEW,"ownerId":"owner","authorName":replayed.then_some("Anna"),
                        "createdAt":"2024-02-29T03:04:05.678Z","commentsCount":1
                    }),
                    Action::Delete => json!({"commentsCount":0}),
                    Action::MobileCreate => {
                        json!({"status":201,"result":{"id":NEW},"replayed":replayed})
                    }
                    Action::Edit => {
                        json!({"status":200,"result":{"id":EXISTING.to_lowercase()},"replayed":replayed})
                    }
                };
                expect_json(
                    checked_reply(&cmd, valid.clone()).unwrap(),
                    200,
                    valid.clone(),
                )
                .await;
                if action == Action::WebCreate {
                    let mut empty = valid.clone();
                    empty["commentsCount"] = json!(0);
                    assert!(checked_reply(&cmd, empty).is_none());
                }
                for field in valid.as_object().unwrap().keys() {
                    let mut missing = valid.clone();
                    missing.as_object_mut().unwrap().remove(field);
                    assert!(checked_reply(&cmd, missing).is_none());
                }
                for (field, bad) in [
                    ("id", json!(NEW.to_uppercase())),
                    ("id", json!(KEY.to_lowercase())),
                    ("ownerId", json!(" ")),
                    ("authorName", json!(false)),
                    ("createdAt", json!("2023-02-29T03:04:05.678Z")),
                    ("createdAt", json!("2024-02-29T03:04:05Z")),
                    ("createdAt", json!("2024-02-29T03:04:60.123Z")),
                    ("createdAt", json!("2024-02-29T03:04:05.678+00:00")),
                    ("commentsCount", json!(-1)),
                    ("commentsCount", json!(1.5)),
                    ("commentsCount", json!(2147483648_i64)),
                    ("commentsCount", json!("1")),
                    ("result", json!({"id":KEY.to_lowercase()})),
                    ("result", json!({"id":cmd.comment,"extra":null})),
                    (
                        "result",
                        json!({"id":cmd.comment.to_string().to_uppercase()}),
                    ),
                    (
                        "status",
                        json!(if action == Action::Edit { 201 } else { 200 }),
                    ),
                    ("replayed", json!(1)),
                    ("code", json!("unexecuted")),
                    ("extra", Value::Null),
                ] {
                    let mut wrong = valid.clone();
                    wrong[field] = bad;
                    assert!(checked_reply(&cmd, wrong).is_none(), "{field}");
                }
            }
        }
    }

    #[tokio::test]
    async fn only_the_exact_handoff_retains_the_claim_and_signals_bun() {
        for (method, route, action) in CASES {
            let cmd = parse(&method, &path(route), &envelope(action)).unwrap();
            for bad in [
                Value::Null,
                json!({}),
                json!("unexecuted"),
                json!({"code":"unexecuted","extra":null}),
                json!({"code":"K0007"}),
            ] {
                assert!(checked_reply(&cmd, bad).is_none());
            }
            let reply = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
            assert_eq!(reply.status(), 204);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
            for (state, status, code, allowed) in [
                ("22023", 400, "invalid", true),
                ("K0001", 409, "replay", true),
                ("K0002", 409, "idempotency_key_reused", action.keyed()),
                ("K0003", 409, "id_taken", action == Action::MobileCreate),
                (
                    "K0004",
                    404,
                    "not_found",
                    matches!(action, Action::Edit | Action::Delete),
                ),
                ("K0006", 404, "post_not_found", true),
                ("K0009", 403, "forbidden", action == Action::Delete),
                ("K0007", 500, "internal_error", true),
                ("57014", 500, "internal_error", true),
            ] {
                let (status, code) = if allowed {
                    (status, code)
                } else {
                    (500, "internal_error")
                };
                expect_json(failure(Some(state), action), status, json!({"code":code})).await;
            }
            expect_json(failure(None, action), 500, json!({"code":"internal_error"})).await;
        }
    }

    #[tokio::test]
    async fn only_bounded_valid_requests_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid(NEW).unwrap(),
            }))
            .layer(middleware::from_fn(crate::observe));
        for (method, route, action) in CASES {
            let raw = envelope(action).to_string();
            let room = 8192 - raw.len();
            for (verb, body, status) in [
                (Method::PUT, raw.clone(), 405),
                (method.clone(), "[]".to_owned(), 400),
                (
                    method.clone(),
                    format!("{raw}{}", " ".repeat(room + 1)),
                    413,
                ),
                (method, format!("{raw}{}", " ".repeat(room)), 500),
            ] {
                let request = Request::builder()
                    .method(verb)
                    .uri(path(route))
                    .body(Body::from(body))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status(), status);
                assert_eq!(reply.headers()["x-kamille-route"], route);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
