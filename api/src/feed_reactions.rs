//! Web feed reactions. Bind the signed path to a single command before
//! claiming it. Validate the entire result before committing or notifying.
use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, post},
};
use chrono::{Datelike, NaiveDate, Weekday};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) const COMMENT_LIMIT: usize = 16_384;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/feed/updates/{key}/likes", post(write))
        .route("/api/feed/updates/{key}/likes", delete(write))
        .route("/api/feed/updates/{key}/comments", post(write))
        .route(
            "/api/feed/updates/{key}/comments/{commentId}",
            delete(write),
        )
        .route("/api/feed/update-comments/{id}/likes", post(write))
        .route("/api/feed/update-comments/{id}/likes", delete(write))
        .layer(DefaultBodyLimit::max(COMMENT_LIMIT))
}

// The public key parser accepts lowercase, hyphenated UUIDs regardless
// of version. Decode only colons, never arbitrary or double escapes.
pub(crate) fn update_key(raw: &str) -> Option<String> {
    let key = raw.replace("%3A", ":").replace("%3a", ":");
    let parts: Vec<_> = key.split(':').collect();
    let id = match parts.as_slice() {
        ["book", id, "started" | "finished"] | ["watch-log" | "spotify-playlist", id] => *id,
        [kind @ ("watch-episodes" | "github-week"), id, day] => {
            let date = day.parse::<NaiveDate>().ok()?;
            if !(0..=9999).contains(&date.year())
                || date.to_string() != *day
                || (*kind == "github-week" && date.weekday() != Weekday::Mon)
            {
                return None;
            }
            *id
        }
        _ => return None,
    };
    (Uuid::parse_str(id).ok()?.to_string() == id).then_some(key)
}

struct Command {
    action: &'static str,
    key: Option<String>,
    comment: Option<Uuid>,
    body: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    body: String,
}

fn command(method: &Method, uri: &Uri, bytes: &[u8]) -> Option<Command> {
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let path: Vec<_> = uri.path().split('/').collect();
    let (action, key, comment) = match (method, path.as_slice()) {
        (&Method::POST, ["", "api", "feed", "updates", k, "likes"]) => {
            ("like", Some(update_key(k)?), None)
        }
        (&Method::DELETE, ["", "api", "feed", "updates", k, "likes"]) => {
            ("unlike", Some(update_key(k)?), None)
        }
        (&Method::POST, ["", "api", "feed", "updates", k, "comments"]) => {
            ("add_comment", Some(update_key(k)?), None)
        }
        (&Method::DELETE, ["", "api", "feed", "updates", k, "comments", id]) => (
            "delete_comment",
            Some(update_key(k)?),
            Some(parse_uuid(id)?),
        ),
        (&Method::POST, ["", "api", "feed", "update-comments", id, "likes"]) => {
            ("like_comment", None, Some(parse_uuid(id)?))
        }
        (&Method::DELETE, ["", "api", "feed", "update-comments", id, "likes"]) => {
            ("unlike_comment", None, Some(parse_uuid(id)?))
        }
        _ => return None,
    };
    let body = if action == "add_comment" {
        let Add { body } = serde_json::from_slice(bytes).ok()?;
        if body.contains('\0') || !(1..=2000).contains(&body.encode_utf16().count()) {
            return None;
        }
        Some(body)
    } else {
        if serde_json::from_slice::<Value>(bytes).ok()? != json!({}) {
            return None;
        }
        None
    };
    Some(Command {
        action,
        key,
        comment,
        body,
    })
}

fn count(value: &Value) -> bool {
    value.as_u64().is_some_and(|n| n <= i32::MAX as u64)
}

fn checked(cmd: &Command, user: &str, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if (cmd.key.is_some() && value == json!({"code":"not_found"}))
        || (cmd.comment.is_some() && value == json!({"code":"comment_not_found"}))
    {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    if cmd.action == "delete_comment" && value == json!({"code":"forbidden"}) {
        return Some((StatusCode::FORBIDDEN, Json(value)).into_response());
    }
    let fields = value.as_object()?.len();
    if matches!(cmd.action, "like" | "add_comment") && value["ownerId"].as_str()?.trim().is_empty()
    {
        return None;
    }
    let ok = match cmd.action {
        "add_comment" => {
            let c = &value["comment"];
            fields == 3
                && count(&value["commentsCount"])
                && value["commentsCount"] != 0
                && c.as_object()?.len() == 10
                && parse_uuid(c["id"].as_str()?).is_some()
                && c["updateKey"].as_str() == cmd.key.as_deref()
                && c["userId"] == user
                && c["body"].as_str() == cmd.body.as_deref()
                && c["likesCount"] == 0
                && c["didUserLike"] == false
                && c.get("authorImage")?.is_null()
                && (c.get("authorName")?.is_null() || c["authorName"].is_string())
                && ["createdAt", "updatedAt"].iter().all(|k| {
                    c[k].as_str()
                        .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok())
                })
        }
        "delete_comment" => fields == 1 && count(&value["commentsCount"]),
        _ => {
            count(&value["likesCount"])
                && (!matches!(cmd.action, "like" | "like_comment") || value["likesCount"] != 0)
                && value["liked"] == matches!(cmd.action, "like" | "like_comment")
                && if cmd.action == "like" {
                    fields == 4 && value["created"].is_boolean()
                } else {
                    fields == 2
                }
        }
    };
    ok.then(|| Json(value).into_response())
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "feed write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &bytes) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_feed_reaction($1,$2,$3,$4,$5,$6)",
    )
    .bind(&v.user_id)
    .bind(v.operation_id)
    .bind(cmd.action)
    .bind(&cmd.key)
    .bind(cmd.comment)
    .bind(&cmd.body)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => checked(&cmd, &v.user_id, value),
        Err(e) => {
            let code = e.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "6b5bcb49-25da-495c-85ca-b3249b866139";
    #[test]
    fn only_canonical_update_keys() {
        for good in [
            format!("book%3A{ID}%3astarted"),
            format!("watch-log:{ID}"),
            format!("watch-episodes:{ID}:2024-02-29"),
            format!("github-week:{ID}:2026-01-05"),
            format!("spotify-playlist:{ID}"),
        ] {
            assert!(update_key(&good).is_some())
        }
        for bad in [
            format!("book%253A{ID}:started"),
            format!("book:{ID}:stopped"),
            format!("watch-log:{}", ID.to_uppercase()),
            format!("watch-episodes:{ID}:2025-02-29"),
            format!("github-week:{ID}:2026-01-06"),
        ] {
            assert!(update_key(&bad).is_none())
        }
    }
    #[test]
    fn comment_body_counts_code_units_and_cannot_rebind_target() {
        let uri = format!("/api/feed/updates/book%3A{ID}%3Afinished/comments")
            .parse()
            .unwrap();
        for bad in [
            json!({"body":"x","userId":"other"}),
            json!({"body":"😀".repeat(1001)}),
            json!({"body":"\0"}),
            json!(["ok"]),
            json!({}),
        ] {
            assert!(command(&Method::POST, &uri, bad.to_string().as_bytes()).is_none());
        }
        let raw = json!({"body":"😀".repeat(1000)}).to_string();
        let cmd = command(&Method::POST, &uri, raw.as_bytes()).unwrap();
        assert_eq!(cmd.key.unwrap(), format!("book:{ID}:finished"));
        assert!(command(&Method::DELETE, &uri, raw.as_bytes()).is_none());
    }
    #[test]
    fn reply_cannot_change_like_direction_or_leak_fields() {
        let uri = format!("/api/feed/update-comments/{ID}/likes")
            .parse()
            .unwrap();
        let cmd = command(&Method::DELETE, &uri, b"{}").unwrap();
        assert_eq!(cmd.comment.unwrap().to_string(), ID);
        for bad in [
            json!({"liked":true,"likesCount":1}),
            json!({"liked":false,"likesCount":-1}),
            json!({"liked":false,"likesCount":0,"ownerId":"private"}),
            json!({"code":"unexecuted","extra":true}),
        ] {
            assert!(checked(&cmd, "u", bad).is_none())
        }
        assert!(checked(&cmd, "u", json!({"liked":false,"likesCount":0})).is_some());
    }
}
